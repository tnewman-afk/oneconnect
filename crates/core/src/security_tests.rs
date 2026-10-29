// SPDX-License-Identifier: GPL-3.0-only
use super::*;
type Wire = tokio_rustls::client::TlsStream<TcpStream>;
fn server(dir: &Path) -> Arc<Engine> {
    Engine::start(EngineConfig {
        storage_dir: dir.join("server"),
        receive_dir: dir.join("received"),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap()
}
fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}
async fn attacker(engine: &Engine, dir: &Path) -> (Wire, String, String) {
    let identity = Identity::load(&dir.join("attacker")).unwrap();
    let tcp = TcpStream::connect(("127.0.0.1", engine.snapshot().local_device.port))
        .await
        .unwrap();
    let mut tls = TlsConnector::from(identity.client().unwrap())
        .connect("oneconnect.local".try_into().unwrap(), tcp)
        .await
        .unwrap();
    let exporter = tls
        .get_ref()
        .1
        .export_keying_material([0u8; 32], b"EXPORTER-OneConnect-Pair-v1", None)
        .unwrap();
    protocol::write_frame(
        &mut tls,
        Frame::Control(Control::Hello {
            version: protocol::VERSION,
            id: identity.id.clone(),
            name: "Test peer".into(),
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
    let hello = protocol::read_frame_skipping_announcements(&mut tls)
        .await
        .unwrap();
    assert!(matches!(hello, Frame::Control(Control::Hello { .. })));
    (tls, identity.id, hex::encode(exporter))
}
async fn await_request(engine: &Engine) {
    for _ in 0..100 {
        if !engine.snapshot().pairing_requests.is_empty() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("no pairing request");
}
async fn await_offline(engine: &Engine) {
    for _ in 0..100 {
        if engine.snapshot().peers.iter().all(|p| !p.online) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("peer remained online");
}

#[test]
fn unpaired_tls_peer_cannot_send_content() {
    let dir = tempfile::tempdir().unwrap();
    let engine = server(dir.path());
    runtime().block_on(async {
        let (mut wire, _, _) = attacker(&engine, dir.path()).await;
        await_request(&engine).await;
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::Text {
                id: uuid::Uuid::new_v4().to_string(),
                text: "unapproved".into(),
                kind: "text".into(),
            }),
        )
        .await
        .unwrap();
        await_offline(&engine).await;
        assert!(engine.snapshot().received_messages().is_empty());
        assert!(engine.snapshot().pairing_requests.is_empty());
    });
    engine.stop();
}

#[test]
fn malformed_lengths_and_stale_pairing_approvals_close_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let engine = server(dir.path());
    runtime().block_on(async {
        let (mut wire, _, _) = attacker(&engine, dir.path()).await;
        await_request(&engine).await;
        wire.write_u32(u32::MAX).await.unwrap();
        wire.flush().await.unwrap();
        await_offline(&engine).await;
        let (mut wire, _, _) = attacker(&engine, dir.path()).await;
        await_request(&engine).await;
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::PairApprove {
                session: "previous-session".into(),
            }),
        )
        .await
        .unwrap();
        await_offline(&engine).await;
        assert!(engine.snapshot().peers.iter().all(|p| !p.paired));
    });
    engine.stop();
}

#[test]
fn corrupt_transfer_is_not_published_and_message_replay_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let engine = server(dir.path());
    runtime().block_on(async {
        let (mut wire, _, session) = attacker(&engine, dir.path()).await;
        await_request(&engine).await;
        let request = engine.snapshot().pairing_requests[0].id.clone();
        engine.approve_pairing(&request).unwrap();
        protocol::write_frame(&mut wire, Frame::Control(Control::PairApprove { session }))
            .await
            .unwrap();
        let approval = protocol::read_frame_skipping_announcements(&mut wire)
            .await
            .unwrap();
        assert!(matches!(
            approval,
            Frame::Control(Control::PairApprove { .. })
        ));
        for _ in 0..100 {
            if engine.snapshot().peers.iter().any(|p| p.paired) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let id = uuid::Uuid::new_v4();
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileOffer {
                id: id.to_string(),
                name: "Corrupt.txt".into(),
                size: 3,
                sha256: "00".repeat(32),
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
                data: b"abc".to_vec(),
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
            Frame::Control(Control::FileResult { ok: false, .. })
        ));
        assert!(!dir.path().join("received/Corrupt.txt").exists());
        assert_eq!(
            std::fs::read_dir(dir.path().join("received"))
                .unwrap()
                .count(),
            0
        );
        let corrupt_id = id.to_string();
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::Cancel {
                id: corrupt_id.clone(),
            }),
        )
        .await
        .unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        for _ in 0..2 {
            protocol::write_frame(
                &mut wire,
                Frame::Control(Control::Text {
                    id: id.clone(),
                    text: "once".into(),
                    kind: "text".into(),
                }),
            )
            .await
            .unwrap();
        }
        await_offline(&engine).await;
        assert_eq!(engine.snapshot().received_messages().len(), 1);
        assert_eq!(
            engine
                .snapshot()
                .transfers
                .iter()
                .find(|t| t.id == corrupt_id)
                .unwrap()
                .status,
            "failed"
        );
    });
    engine.stop();
}

#[test]
fn network_plaintext_never_becomes_a_device_session() {
    let dir = tempfile::tempdir().unwrap();
    let engine = server(dir.path());
    runtime().block_on(async {
        let mut tcp = TcpStream::connect(("127.0.0.1", engine.snapshot().local_device.port))
            .await
            .unwrap();
        tcp.write_all(b"{\"type\":\"hello\",\"name\":\"Plaintext\"}\n")
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(engine.snapshot().pairing_requests.is_empty());
    });
    engine.stop();
}

#[test]
fn reconnect_checks_the_expected_identity_before_sending_device_details() {
    let dir = tempfile::tempdir().unwrap();
    let a = Engine::start(EngineConfig {
        storage_dir: dir.path().join("a"),
        receive_dir: dir.path().join("a-received"),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap();
    let b = server(&dir.path().join("b"));
    let address = SocketAddr::from(([127, 0, 0, 1], b.snapshot().local_device.port));
    runtime().block_on(async {
        assert!(a
            .clone()
            .connect_async(address, Some("ff".repeat(32)))
            .await
            .is_err());
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert!(a.snapshot().pairing_requests.is_empty());
        assert!(b.snapshot().pairing_requests.is_empty());
    });
    a.stop();
    b.stop();
}

#[test]
fn platform_keystore_path_checks_key_match_and_keeps_private_key_off_disk() {
    let dir = tempfile::tempdir().unwrap();
    let a = create_identity().unwrap();
    let b = create_identity().unwrap();
    let config = EngineConfig {
        storage_dir: dir.path().join("state"),
        receive_dir: dir.path().join("received"),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    };
    assert!(Engine::start_with_identity(
        config.clone(),
        a.certificate_der.clone(),
        b.private_key_pkcs8
    )
    .is_err());
    let engine =
        Engine::start_with_identity(config.clone(), a.certificate_der, a.private_key_pkcs8)
            .unwrap();
    assert!(!config.storage_dir.join("identity.key").exists());
    engine.stop();
}

#[test]
fn malicious_peer_cannot_collide_with_another_devices_transfer() {
    let dir = tempfile::tempdir().unwrap();
    let engine = server(dir.path());
    runtime().block_on(async {
        let (mut wire, _, session) = attacker(&engine, dir.path()).await;
        await_request(&engine).await;
        engine
            .approve_pairing(&engine.snapshot().pairing_requests[0].id)
            .unwrap();
        protocol::write_frame(&mut wire, Frame::Control(Control::PairApprove { session }))
            .await
            .unwrap();
        let _ = protocol::read_frame_skipping_announcements(&mut wire)
            .await
            .unwrap();
        for _ in 0..100 {
            if engine.snapshot().peers.iter().any(|p| p.paired) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let id = uuid::Uuid::new_v4().to_string();
        engine
            .add_transfer(Transfer {
                id: id.clone(),
                peer_id: "other-device".into(),
                file_name: "Original.txt".into(),
                total_bytes: 999,
                transferred_bytes: 10,
                direction: "send".into(),
                status: "sending".into(),
                error: None,
                started_at: 0,
                folder: None,
            })
            .unwrap();
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::FileOffer {
                id: id.clone(),
                name: "Collision.txt".into(),
                size: 3,
                sha256: hex::encode(Sha256::digest(b"abc")),
            }),
        )
        .await
        .unwrap();
        await_offline(&engine).await;
        let snapshot = engine.snapshot();
        assert_eq!(snapshot.transfers.len(), 1);
        let original = &snapshot.transfers[0];
        assert_eq!(original.file_name, "Original.txt");
        assert_eq!(original.transferred_bytes, 10);
        assert_eq!(original.status, "sending");
        assert_eq!(
            std::fs::read_dir(dir.path().join("received"))
                .unwrap()
                .count(),
            0
        );
    });
    engine.stop();
}
