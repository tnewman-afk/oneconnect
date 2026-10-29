// SPDX-License-Identifier: GPL-3.0-only
//! Controlled TLS peer lets revocation happen mid-frame without timing a disk.
use super::*;
type Wire = tokio_rustls::client::TlsStream<TcpStream>;

async fn paired_wire(engine: &Engine, identity: &Identity) -> Wire {
    let tcp = TcpStream::connect(("127.0.0.1", engine.snapshot().local_device.port))
        .await
        .unwrap();
    let mut wire = TlsConnector::from(identity.client().unwrap())
        .connect("oneconnect.local".try_into().unwrap(), tcp)
        .await
        .unwrap();
    let session = hex::encode(
        wire.get_ref()
            .1
            .export_keying_material([0u8; 32], b"EXPORTER-OneConnect-Pair-v1", None)
            .unwrap(),
    );
    protocol::write_frame(
        &mut wire,
        Frame::Control(Control::Hello {
            version: protocol::VERSION,
            id: identity.id.clone(),
            name: "Controlled peer".into(),
            platform: "test".into(),
            device_type: "unknown".into(),
            port: 53317,
            paired: false,
            guest: false,
            invitation: None,
        }),
    )
    .await
    .unwrap();
    assert!(matches!(
        protocol::read_frame_skipping_announcements(&mut wire)
            .await
            .unwrap(),
        Frame::Control(Control::Hello { .. })
    ));
    until(|| !engine.snapshot().pairing_requests.is_empty()).await;
    engine
        .approve_pairing(&engine.snapshot().pairing_requests[0].id)
        .unwrap();
    protocol::write_frame(&mut wire, Frame::Control(Control::PairApprove { session }))
        .await
        .unwrap();
    assert!(matches!(
        protocol::read_frame_skipping_announcements(&mut wire)
            .await
            .unwrap(),
        Frame::Control(Control::PairApprove { .. })
    ));
    until(|| engine.snapshot().peers.iter().any(|p| p.paired)).await;
    wire
}

async fn next_offer(wire: &mut Wire) -> String {
    loop {
        match protocol::read_frame_skipping_announcements(wire)
            .await
            .unwrap()
        {
            Frame::Control(Control::FileOffer { id, .. }) => return id,
            Frame::Control(Control::Cancel { .. }) => {}
            _ => panic!("Expected outgoing offer"),
        }
    }
}
async fn await_pong(wire: &mut Wire) {
    loop {
        if matches!(
            protocol::read_frame_skipping_announcements(wire)
                .await
                .unwrap(),
            Frame::Control(Control::Pong { .. })
        ) {
            return;
        }
    }
}

async fn until(mut predicate: impl FnMut() -> bool) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    while !predicate() {
        assert!(
            tokio::time::Instant::now() < deadline,
            "Permission test timed out"
        );
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[test]
fn revocation_cancels_active_receive_mid_frame_without_losing_framing() {
    let root = tempfile::tempdir().unwrap();
    let engine = Engine::start(EngineConfig {
        storage_dir: root.path().join("state"),
        receive_dir: root.path().join("received"),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap();
    let identity = Identity::load(&root.path().join("client")).unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let tcp = TcpStream::connect(("127.0.0.1", engine.snapshot().local_device.port))
            .await
            .unwrap();
        let mut wire = TlsConnector::from(identity.client().unwrap())
            .connect("oneconnect.local".try_into().unwrap(), tcp)
            .await
            .unwrap();
        let session = hex::encode(
            wire.get_ref()
                .1
                .export_keying_material([0u8; 32], b"EXPORTER-OneConnect-Pair-v1", None)
                .unwrap(),
        );
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::Hello {
                version: protocol::VERSION,
                id: identity.id.clone(),
                name: "Controlled sender".into(),
                platform: "test".into(),
                device_type: "unknown".into(),
                port: 53317,
                paired: false,
                guest: false,
                invitation: None,
            }),
        )
        .await
        .unwrap();
        assert!(matches!(
            protocol::read_frame_skipping_announcements(&mut wire)
                .await
                .unwrap(),
            Frame::Control(Control::Hello { .. })
        ));
        until(|| !engine.snapshot().pairing_requests.is_empty()).await;
        engine
            .approve_pairing(&engine.snapshot().pairing_requests[0].id)
            .unwrap();
        protocol::write_frame(&mut wire, Frame::Control(Control::PairApprove { session }))
            .await
            .unwrap();
        assert!(matches!(
            protocol::read_frame_skipping_announcements(&mut wire)
                .await
                .unwrap(),
            Frame::Control(Control::PairApprove { .. })
        ));
        until(|| engine.snapshot().peers.iter().any(|p| p.paired)).await;
        let id = uuid::Uuid::new_v4();
        let chunk = vec![13u8; protocol::CHUNK_SIZE];
        let full = vec![13u8; protocol::CHUNK_SIZE * 2];
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileOffer {
                id: id.to_string(),
                name: "Revoked.bin".into(),
                size: full.len() as u64,
                sha256: hex::encode(Sha256::digest(&full)),
            }),
        )
        .await
        .unwrap();
        assert!(matches!(
            protocol::read_frame_skipping_announcements(&mut wire)
                .await
                .unwrap(),
            Frame::Control(Control::FileAccept { .. })
        ));
        protocol::write_frame(
            &mut wire,
            Frame::Chunk {
                id,
                data: chunk.clone(),
            },
        )
        .await
        .unwrap();
        until(|| {
            engine
                .snapshot()
                .transfers
                .iter()
                .any(|t| t.id == id.to_string() && t.transferred_bytes == chunk.len() as u64)
        })
        .await;
        wire.write_u32((protocol::CHUNK_SIZE + 17) as u32)
            .await
            .unwrap();
        wire.write_all(&[2]).await.unwrap();
        wire.write_all(id.as_bytes()).await.unwrap();
        wire.write_all(&chunk[..5]).await.unwrap();
        wire.flush().await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        engine
            .set_permission(&identity.id, "files", "block")
            .unwrap();
        until(|| {
            std::fs::read_dir(root.path().join("received"))
                .unwrap()
                .count()
                == 0
        })
        .await;
        assert_eq!(engine.snapshot().transfers[0].status, "cancelled");
        assert!(matches!(
            protocol::read_frame_skipping_announcements(&mut wire)
                .await
                .unwrap(),
            Frame::Control(Control::FileResult { ok: false, .. })
        ));
        wire.write_all(&chunk[5..]).await.unwrap();
        wire.flush().await.unwrap();
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileEnd { id: id.to_string() }),
        )
        .await
        .unwrap();
        protocol::write_frame(&mut wire, Frame::Control(Control::Ping { nonce: 7 }))
            .await
            .unwrap();
        assert!(matches!(
            protocol::read_frame_skipping_announcements(&mut wire)
                .await
                .unwrap(),
            Frame::Control(Control::Pong { .. })
        ));
        assert!(!root.path().join("received/Revoked.bin").exists());
        assert!(engine.snapshot().peers[0].online);
        engine
            .set_permission(&identity.id, "files", "allow")
            .unwrap();
        let id = uuid::Uuid::new_v4();
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileOffer {
                id: id.to_string(),
                name: "Allowed.txt".into(),
                size: 3,
                sha256: hex::encode(Sha256::digest(b"yes")),
            }),
        )
        .await
        .unwrap();
        assert!(matches!(
            protocol::read_frame_skipping_announcements(&mut wire)
                .await
                .unwrap(),
            Frame::Control(Control::FileAccept { .. })
        ));
        protocol::write_frame(
            &mut wire,
            Frame::Chunk {
                id,
                data: b"yes".to_vec(),
            },
        )
        .await
        .unwrap();
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileEnd { id: id.to_string() }),
        )
        .await
        .unwrap();
        assert!(matches!(
            protocol::read_frame_skipping_announcements(&mut wire)
                .await
                .unwrap(),
            Frame::Control(Control::FileResult { ok: true, .. })
        ));
        assert_eq!(
            std::fs::read(root.path().join("received/Allowed.txt")).unwrap(),
            b"yes"
        );
    });
    engine.stop();
}

#[test]
fn late_acceptance_and_success_after_cancellation_do_not_break_other_jobs() {
    let root = tempfile::tempdir().unwrap();
    let engine = Engine::start(EngineConfig {
        storage_dir: root.path().join("state"),
        receive_dir: root.path().join("received"),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap();
    let identity = Identity::load(&root.path().join("peer")).unwrap();
    let path = root.path().join("Small.txt");
    std::fs::write(&path, b"yes").unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut wire = paired_wire(&engine, &identity).await;
        let id = engine.send_file(&identity.id, &path).unwrap();
        assert_eq!(next_offer(&mut wire).await, id);
        engine.cancel_transfer(&id).unwrap();
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileAccept { id: id.clone() }),
        )
        .await
        .unwrap();
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileResult {
                id: id.clone(),
                ok: true,
                error: None,
            }),
        )
        .await
        .unwrap();
        protocol::write_frame(&mut wire, Frame::Control(Control::Ping { nonce: 7 }))
            .await
            .unwrap();
        await_pong(&mut wire).await;
        assert!(engine.snapshot().peers[0].online);
        assert_eq!(
            engine
                .snapshot()
                .transfers
                .iter()
                .find(|t| t.id == id)
                .unwrap()
                .status,
            "cancelled"
        );
        let next = engine.send_file(&identity.id, &path).unwrap();
        assert_eq!(next_offer(&mut wire).await, next);
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileAccept { id: next.clone() }),
        )
        .await
        .unwrap();
        let data = loop {
            match protocol::read_frame_skipping_announcements(&mut wire)
                .await
                .unwrap()
            {
                Frame::Chunk { data, .. } => break data,
                Frame::Control(Control::Cancel { .. }) => continue,
                _ => panic!("Expected streamed bytes"),
            }
        };
        assert_eq!(data, b"yes");
        assert!(matches!(
            protocol::read_frame_skipping_announcements(&mut wire)
                .await
                .unwrap(),
            Frame::Control(Control::FileEnd { .. })
        ));
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileResult {
                id: next.clone(),
                ok: true,
                error: None,
            }),
        )
        .await
        .unwrap();
        until(|| {
            engine
                .snapshot()
                .transfers
                .iter()
                .any(|t| t.id == next && t.status == "complete")
        })
        .await;
        assert!(engine.snapshot().peers[0].online);
    });
    engine.stop();
}

#[test]
fn negative_completion_remains_failed_when_backpressured_progress_resumes() {
    let root = tempfile::tempdir().unwrap();
    let engine = Engine::start(EngineConfig {
        storage_dir: root.path().join("state"),
        receive_dir: root.path().join("received"),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap();
    let identity = Identity::load(&root.path().join("peer")).unwrap();
    let path = root.path().join("Backpressure.bin");
    std::fs::File::create(&path)
        .unwrap()
        .set_len(8 * 1024 * 1024)
        .unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        let mut wire = paired_wire(&engine, &identity).await;
        let id = engine.send_file(&identity.id, &path).unwrap();
        assert_eq!(next_offer(&mut wire).await, id);
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileAccept { id: id.clone() }),
        )
        .await
        .unwrap();
        until(|| {
            engine
                .snapshot()
                .transfers
                .iter()
                .any(|t| t.id == id && t.transferred_bytes > 0)
        })
        .await;
        tokio::time::sleep(Duration::from_millis(80)).await;
        assert!(
            engine
                .snapshot()
                .transfers
                .iter()
                .find(|t| t.id == id)
                .unwrap()
                .transferred_bytes
                < 8 * 1024 * 1024,
            "Fixture needs sender backpressure"
        );
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileResult {
                id: id.clone(),
                ok: false,
                error: Some(FILE_PERMISSION_DENIED.into()),
            }),
        )
        .await
        .unwrap();
        until(|| {
            engine
                .snapshot()
                .transfers
                .iter()
                .any(|t| t.id == id && t.status == "failed")
        })
        .await;
        loop {
            if matches!(
                protocol::read_frame_skipping_announcements(&mut wire)
                    .await
                    .unwrap(),
                Frame::Control(Control::Cancel { .. })
            ) {
                break;
            }
        }
        protocol::write_frame(&mut wire, Frame::Control(Control::Ping { nonce: 7 }))
            .await
            .unwrap();
        await_pong(&mut wire).await;
        let snapshot = engine.snapshot();
        let transfer = snapshot.transfers.iter().find(|t| t.id == id).unwrap();
        assert_eq!(transfer.status, "failed");
        assert_eq!(transfer.error.as_deref(), Some(FILE_PERMISSION_DENIED));
        assert!(snapshot.peers[0].online);
    });
    engine.stop();
}
