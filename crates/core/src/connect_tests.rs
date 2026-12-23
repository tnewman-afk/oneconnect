// SPDX-License-Identifier: GPL-3.0-only
//! Connection receipts come from a validated session, including failure and
//! cancellation paths exercised with an independent TLS server.
use super::*;

type ServerWire = tokio_rustls::server::TlsStream<TcpStream>;

fn engine(root: &Path, name: &str) -> Arc<Engine> {
    Engine::start(EngineConfig {
        storage_dir: root.join(name).join("state"),
        receive_dir: root.join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap()
}
fn until(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        assert!(Instant::now() < deadline, "Connection state did not settle");
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn address(engine: &Engine) -> String {
    format!("127.0.0.1:{}", engine.snapshot().local_device.port)
}
fn runtime() -> Runtime {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap()
}
pub(super) fn controlled<F, Fut>(
    runtime: &Runtime,
    identity: Identity,
    interaction: F,
) -> (SocketAddr, JoinHandle<()>)
where
    F: FnOnce(ServerWire, String) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = ()> + Send + 'static,
{
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let address = listener.local_addr().unwrap();
    let task = runtime.spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let wire = TlsAcceptor::from(identity.server().unwrap())
            .accept(stream)
            .await
            .unwrap();
        interaction(wire, identity.id).await;
    });
    (address, task)
}
fn hello(id: String) -> Frame {
    Frame::Control(Control::Hello {
        version: protocol::VERSION,
        id,
        name: "Controlled peer".into(),
        platform: "test".into(),
        device_type: "unknown".into(),
        port: 53317,
        paired: false,
        guest: false,
        invitation: None,
    })
}

#[test]
fn outgoing_receipt_selects_its_exact_request_amid_unrelated_incoming_requests() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let incoming = engine(root.path(), "Incoming");
    let outgoing = engine(root.path(), "Outgoing");
    incoming.connect(&address(&local)).unwrap();
    until(|| local.snapshot().pairing_requests.len() == 1);
    let unrelated = local.snapshot().pairing_requests[0].clone();
    let receipt = local.connect_with_receipt(&address(&outgoing)).unwrap();
    assert_eq!(receipt.peer_id, outgoing.snapshot().local_device.id);
    assert!(!receipt.paired);
    assert_eq!(
        receipt.pairing_request_id.as_deref(),
        Some(receipt.session_id.as_str())
    );
    assert_ne!(receipt.session_id, unrelated.id);
    let snapshot = local.snapshot();
    assert_eq!(snapshot.pairing_requests.len(), 2);
    assert_eq!(snapshot.pairing_requests[0].id, unrelated.id);
    assert!(snapshot
        .pairing_requests
        .iter()
        .any(|request| request.id == receipt.session_id && request.peer_id == receipt.peer_id));
    assert!(local
        .connect_with_receipt(&address(&outgoing))
        .unwrap_err()
        .to_string()
        .contains("already connected"));
    assert_eq!(local.snapshot().pairing_requests.len(), 2);
    assert_eq!(
        local
            .snapshot()
            .peers
            .iter()
            .filter(|peer| peer.online)
            .count(),
        2
    );
    local.stop();
    incoming.stop();
    outgoing.stop();
}

#[test]
fn trusted_reconnect_receipt_has_no_pairing_request() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let peer = engine(root.path(), "Peer");
    let receipt = local.connect_with_receipt(&address(&peer)).unwrap();
    until(|| !peer.snapshot().pairing_requests.is_empty());
    local
        .approve_pairing(receipt.pairing_request_id.as_ref().unwrap())
        .unwrap();
    peer.approve_pairing(&peer.snapshot().pairing_requests[0].id)
        .unwrap();
    until(|| {
        local.snapshot().peers.iter().any(|p| p.paired)
            && peer.snapshot().peers.iter().any(|p| p.paired)
    });
    local.stop();
    peer.stop();
    drop(local);
    drop(peer);
    std::thread::sleep(Duration::from_millis(80));
    let local = engine(root.path(), "Local");
    let peer = engine(root.path(), "Peer");
    let receipt = local.connect_with_receipt(&address(&peer)).unwrap();
    assert_eq!(receipt.peer_id, peer.snapshot().local_device.id);
    assert!(receipt.paired);
    assert_eq!(receipt.pairing_request_id, None);
    assert!(local.snapshot().pairing_requests.is_empty());
    assert!(local
        .snapshot()
        .peers
        .iter()
        .any(|p| p.id == receipt.peer_id && p.paired && p.online));
    let value = serde_json::to_value(receipt).unwrap();
    assert!(value["peerId"].is_string());
    assert!(value["sessionId"].is_string());
    assert!(value["pairingRequestId"].is_null());
    assert_eq!(value["paired"], true);
    local.stop();
    peer.stop();
}

#[test]
fn invalid_hello_and_early_close_fail_the_connection_instead_of_returning_success() {
    for failure in ["version", "identity", "frame", "close"] {
        let root = tempfile::tempdir().unwrap();
        let local = engine(root.path(), "Local");
        let runtime = runtime();
        let identity = Identity::load(&root.path().join("raw-peer")).unwrap();
        let (address, task) = controlled(&runtime, identity, move |mut wire, id| async move {
            assert!(matches!(
                protocol::read_frame_skipping_announcements(&mut wire)
                    .await
                    .unwrap(),
                Frame::Control(Control::Hello { .. })
            ));
            let frame = match failure {
                "version" => Frame::Control(Control::Hello {
                    version: protocol::VERSION + 1,
                    id,
                    name: "Peer".into(),
                    platform: "test".into(),
                    device_type: "unknown".into(),
                    port: 53317,
                    paired: false,
                    guest: false,
                    invitation: None,
                }),
                "identity" => hello("ff".repeat(32)),
                "frame" => Frame::Control(Control::Ping { nonce: 7 }),
                "close" => return,
                _ => unreachable!(),
            };
            protocol::write_frame(&mut wire, frame).await.unwrap();
        });
        let error = local
            .connect_with_receipt(&address.to_string())
            .unwrap_err()
            .to_string();
        match failure {
            "version" => assert!(error.contains("Unsupported protocol version"), "{error}"),
            "identity" => assert!(error.contains("does not match its certificate"), "{error}"),
            "frame" => assert!(error.contains("Expected device identity"), "{error}"),
            "close" => assert!(!error.is_empty()),
            _ => unreachable!(),
        }
        runtime.block_on(task).unwrap();
        assert!(local.snapshot().pairing_requests.is_empty());
        assert!(lock(&local.state).sessions.is_empty());
        local.stop();
    }
}

#[test]
fn one_connection_deadline_bounds_delayed_hello_and_cleans_up_its_owned_task() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let runtime = runtime();
    let identity = Identity::load(&root.path().join("raw-peer")).unwrap();
    let (address, task) = controlled(&runtime, identity, |mut wire, id| async move {
        protocol::read_frame_skipping_announcements(&mut wire)
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let _ = protocol::write_frame(&mut wire, hello(id)).await;
    });
    let started = Instant::now();
    let error = runtime
        .block_on(local.clone().connect_until(
            address,
            None,
            tokio::time::Instant::now() + Duration::from_millis(150),
        ))
        .unwrap_err();
    assert!(error.to_string().contains("timed out"), "{error}");
    assert!(started.elapsed() < Duration::from_secs(2));
    runtime.block_on(task).unwrap();
    assert!(lock(&local.state).sessions.is_empty());
    assert!(local.snapshot().pairing_requests.is_empty());
    assert!(local.snapshot().peers.iter().all(|p| !p.online));
    local.stop();
}

#[test]
fn abandoned_receipt_and_aborted_session_do_not_leave_pairing_state() {
    for drop_receiver in [true, false] {
        let root = tempfile::tempdir().unwrap();
        let local = engine(root.path(), "Local");
        let peer = engine(root.path(), "Peer");
        let (ready, receiver) = oneshot::channel();
        let receiver = if drop_receiver {
            drop(receiver);
            None
        } else {
            Some(receiver)
        };
        let task = local.runtime.spawn({
            let local = local.clone();
            let address: SocketAddr = address(&peer).parse().unwrap();
            async move {
                let tcp = TcpStream::connect(address).await.unwrap();
                let stream = TlsConnector::from(local.identity.client().unwrap())
                    .connect("oneconnect.local".try_into().unwrap(), tcp)
                    .await
                    .unwrap();
                local
                    .run_session(
                        TlsStream::Client(stream),
                        Link::Ip(address),
                        Some(ready),
                        None,
                    )
                    .await
            }
        });
        if let Some(receiver) = receiver {
            let receipt = local.runtime.block_on(receiver).unwrap().unwrap();
            assert!(local
                .snapshot()
                .pairing_requests
                .iter()
                .any(|r| r.id == receipt.session_id));
            task.abort();
        }
        let result = local.runtime.block_on(task);
        if drop_receiver {
            assert!(result.unwrap().is_err());
        } else {
            assert!(result.unwrap_err().is_cancelled());
        }
        assert!(lock(&local.state).sessions.is_empty());
        assert!(local.snapshot().pairing_requests.is_empty());
        assert!(local.snapshot().peers.iter().all(|p| !p.online));
        local.stop();
        peer.stop();
    }
}

#[test]
fn stale_session_cleanup_cannot_remove_a_newer_same_peer_connection() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let peer = engine(root.path(), "Peer");
    let first = local.connect_with_receipt(&address(&peer)).unwrap();
    let old = lock(&local.state).sessions[&first.peer_id].clone();
    let delayed_cleanup = SessionCleanup {
        engine: local.clone(),
        session: old,
    };
    local
        .reject_pairing(first.pairing_request_id.as_ref().unwrap())
        .unwrap();
    until(|| lock(&peer.state).sessions.is_empty());
    let second = local.connect_with_receipt(&address(&peer)).unwrap();
    assert_ne!(first.session_id, second.session_id);
    drop(delayed_cleanup);
    assert_eq!(
        lock(&local.state).sessions[&second.peer_id].id,
        second.session_id
    );
    assert!(local
        .snapshot()
        .pairing_requests
        .iter()
        .any(|r| r.id == second.session_id));
    assert!(local
        .snapshot()
        .peers
        .iter()
        .any(|p| p.id == second.peer_id && p.online));
    local.stop();
    peer.stop();
}

#[test]
fn cancelled_caller_before_hello_cannot_register_a_late_session() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let runtime = runtime();
    let identity = Identity::load(&root.path().join("raw-peer")).unwrap();
    let (seen, hello_seen) = oneshot::channel();
    let (release, released) = oneshot::channel();
    let (address, server) = controlled(&runtime, identity, |mut wire, id| async move {
        protocol::read_frame_skipping_announcements(&mut wire)
            .await
            .unwrap();
        seen.send(()).unwrap();
        released.await.unwrap();
        let _ = protocol::write_frame(&mut wire, hello(id)).await;
        assert!(protocol::read_frame_skipping_announcements(&mut wire)
            .await
            .is_err());
    });
    runtime.block_on(async {
        let caller = tokio::spawn(local.clone().connect_async(address, None));
        hello_seen.await.unwrap();
        caller.abort();
        assert!(caller.await.unwrap_err().is_cancelled());
        release.send(()).unwrap();
        tokio::time::timeout(Duration::from_secs(2), server)
            .await
            .unwrap()
            .unwrap();
    });
    // Cleanup runs on the engine's runtime and may trail the peer by a moment;
    // a late session that registered for good still fails here.
    let started = Instant::now();
    while !lock(&local.state).sessions.is_empty() && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(lock(&local.state).sessions.is_empty());
    assert!(local.snapshot().pairing_requests.is_empty());
    assert!(local.snapshot().peers.iter().all(|p| !p.online));
    local.stop();
}

#[test]
fn delayed_pairing_completion_after_replacement_unpair_and_stop_cannot_restore_trust() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let peer = engine(root.path(), "Peer");
    let first = local.connect_with_receipt(&address(&peer)).unwrap();
    let stale = lock(&local.state).sessions[&first.peer_id].clone();
    // Model an old callback which observed both approvals before rejection,
    // but has not acquired the state lock to commit pairing yet.
    stale.local_approved.store(true, Ordering::SeqCst);
    stale.remote_approved.store(true, Ordering::SeqCst);
    local
        .reject_pairing(first.pairing_request_id.as_ref().unwrap())
        .unwrap();
    until(|| lock(&peer.state).sessions.is_empty());
    let second = local.connect_with_receipt(&address(&peer)).unwrap();
    assert!(local.complete_pairing(&first.peer_id, &stale).is_err());
    let snapshot = local.snapshot();
    assert!(snapshot
        .pairing_requests
        .iter()
        .any(|r| r.id == second.session_id));
    let current = snapshot
        .peers
        .iter()
        .find(|p| p.id == second.peer_id)
        .unwrap();
    assert!(!current.paired);
    assert_eq!(current.permissions, PeerPermissions::default());
    assert!(lock(&local.state).trusted.is_empty());
    assert!(!root.path().join("Local/state/trusted.json").exists());

    until(|| {
        peer.snapshot()
            .pairing_requests
            .iter()
            .any(|r| r.id == second.session_id)
    });
    local
        .approve_pairing(second.pairing_request_id.as_ref().unwrap())
        .unwrap();
    peer.approve_pairing(&second.session_id).unwrap();
    until(|| local.snapshot().peers.iter().any(|p| p.paired));
    local
        .set_permission(&second.peer_id, "battery", "allow")
        .unwrap();
    let completed = lock(&local.state).sessions[&second.peer_id].clone();
    let trust_path = root.path().join("Local/state/trusted.json");
    let saved = std::fs::read(&trust_path).unwrap();
    // Concurrent completion of the same authorized session is idempotent and
    // must retain any subsequent disclosure decision without writing again.
    local.complete_pairing(&second.peer_id, &completed).unwrap();
    assert_eq!(std::fs::read(&trust_path).unwrap(), saved);
    local.unpair(&second.peer_id).unwrap();
    assert!(local.complete_pairing(&second.peer_id, &completed).is_err());
    let snapshot = local.snapshot();
    let revoked = snapshot
        .peers
        .iter()
        .find(|p| p.id == second.peer_id)
        .unwrap();
    assert!(!revoked.paired && !revoked.online && !revoked.permissions.share_battery);
    let saved: BTreeMap<String, Peer> =
        serde_json::from_slice(&std::fs::read(&trust_path).unwrap()).unwrap();
    assert!(saved.is_empty());
    local.stop();
    assert!(local.complete_pairing(&second.peer_id, &completed).is_err());
    assert!(lock(&local.state).trusted.is_empty());
    peer.stop();
}

fn queued_pairing(local: &Arc<Engine>) -> (String, Arc<Session>, mpsc::Receiver<Frame>) {
    queued_pairing_until(local, Instant::now() + PAIRING_TIMEOUT)
}

fn queued_pairing_until(
    local: &Arc<Engine>,
    pairing_deadline: Instant,
) -> (String, Arc<Session>, mpsc::Receiver<Frame>) {
    let peer_id = "aa".repeat(32);
    let (tx, rx) = mpsc::channel(32);
    let session = Arc::new(Session::new(
        "bb".repeat(32),
        pairing_deadline,
        tx,
        false,
        Duration::from_secs(5),
    ));
    let mut state = lock(&local.state);
    state.snapshot.peers.push(Peer {
        id: peer_id.clone(),
        name: "Queue peer".into(),
        platform: "test".into(),
        device_type: "unknown".into(),
        address: "127.0.0.1:53317".into(),
        paired: false,
        online: true,
        last_seen: now(),
        permissions: PeerPermissions::default(),
        battery: None,
        ..Peer::unpaired("", "", "", "unknown", "")
    });
    state.snapshot.pairing_requests.push(PairingRequest {
        id: session.id.clone(),
        peer_id: peer_id.clone(),
        peer_name: "Queue peer".into(),
        verification_code: "12345 67890".into(),
        approved_locally: false,
        from_code: false,
        bluetooth_attempt: None,
    });
    state.sessions.insert(peer_id.clone(), session.clone());
    (peer_id, session, rx)
}

#[test]
fn expired_request_cannot_record_local_approval_or_return_a_pending_receipt() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let (peer_id, session, rx) =
        queued_pairing_until(&local, Instant::now() - Duration::from_secs(1));
    assert!(local.approve_pairing(&session.id).is_err());
    assert!(Engine::connect_receipt(&lock(&local.state), &peer_id, &session.id).is_err());
    assert!(!session.local_approved.load(Ordering::SeqCst));
    assert!(!local.snapshot().pairing_requests[0].approved_locally);
    assert!(rx.is_empty());
    assert!(lock(&local.state).trusted.is_empty());
    assert!(!root.path().join("Local/state/trusted.json").exists());
    local.stop();
}

#[test]
fn expiry_rejects_a_retry_after_local_consent_without_authorizing_the_session() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let (_, session, rx) = queued_pairing_until(&local, Instant::now() - Duration::from_secs(1));
    session.local_approved.store(true, Ordering::SeqCst);
    session.remote_approved.store(true, Ordering::SeqCst);
    lock(&local.state).snapshot.pairing_requests[0].approved_locally = true;
    assert!(local.approve_pairing(&session.id).is_err());
    assert!(!session.authorized.load(Ordering::SeqCst));
    assert!(rx.is_empty());
    assert!(lock(&local.state).trusted.is_empty());
    assert!(!root.path().join("Local/state/trusted.json").exists());
    local.stop();
}

#[test]
fn expired_both_approved_completion_cannot_persist_trust() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let (peer_id, session, _rx) =
        queued_pairing_until(&local, Instant::now() - Duration::from_secs(1));
    // Model a delayed callback which saw both approvals but did not acquire
    // the commit lock until the consent deadline had passed.
    session.local_approved.store(true, Ordering::SeqCst);
    session.remote_approved.store(true, Ordering::SeqCst);
    assert!(local.complete_pairing(&peer_id, &session).is_err());
    assert!(!session.authorized.load(Ordering::SeqCst));
    assert!(!local.snapshot().peers[0].paired);
    assert!(lock(&local.state).trusted.is_empty());
    assert!(!root.path().join("Local/state/trusted.json").exists());
    local.stop();
}

#[test]
fn pairing_deadline_interrupts_idle_and_partial_frame_reads() {
    let runtime = runtime();
    for partial in [false, true] {
        let root = tempfile::tempdir().unwrap();
        let local = engine(root.path(), "Local");
        let deadline = Instant::now() + Duration::from_secs(1);
        let (peer_id, session, _rx) = queued_pairing_until(&local, deadline);
        let (read, mut write) = tokio::io::duplex(64);
        runtime.block_on(async {
            if partial {
                write.write_all(&[0, 0]).await.unwrap();
            }
            assert!(Instant::now() < deadline);
            let cleanup = SessionCleanup {
                engine: local.clone(),
                session: session.clone(),
            };
            let result = tokio::time::timeout(
                Duration::from_secs(2),
                local.read_session(read, &peer_id, session.clone()),
            )
            .await
            .expect("Consent expiry must wake an idle or incomplete frame read");
            assert!(result.unwrap_err().to_string().contains("Pairing expired"));
            assert!(Instant::now() >= deadline);
            drop(cleanup);
        });
        assert!(lock(&local.state).sessions.is_empty());
        assert!(local.snapshot().pairing_requests.is_empty());
        assert!(local
            .snapshot()
            .peers
            .iter()
            .all(|peer| !peer.online && !peer.paired));
        assert!(lock(&local.state).trusted.is_empty());
        local.stop();
    }
}

#[test]
fn completed_pairing_survives_its_consent_deadline_and_preserves_grants() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let deadline = Instant::now() + Duration::from_secs(1);
    let (peer_id, session, _rx) = queued_pairing_until(&local, deadline);
    local.approve_pairing(&session.id).unwrap();
    session.remote_approved.store(true, Ordering::SeqCst);
    local.complete_pairing(&peer_id, &session).unwrap();
    local.set_permission(&peer_id, "battery", "allow").unwrap();
    std::thread::sleep(
        deadline.saturating_duration_since(Instant::now()) + Duration::from_millis(10),
    );
    local.complete_pairing(&peer_id, &session).unwrap();
    assert!(session.authorized.load(Ordering::SeqCst));
    assert!(local.snapshot().peers[0].permissions.share_battery);
    assert!(
        Engine::connect_receipt(&lock(&local.state), &peer_id, &session.id)
            .unwrap()
            .paired
    );
    local.send_text(&peer_id, "Still paired", "text").unwrap();
    local.stop();
}

#[test]
fn full_writer_queue_keeps_approval_retryable_and_never_prevents_local_rejection() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let (_, session, mut rx) = queued_pairing(&local);
    for _ in 0..32 {
        session
            .tx
            .try_send(Frame::Control(Control::Ping { nonce: 7 }))
            .unwrap();
    }
    assert!(local
        .approve_pairing(&session.id)
        .unwrap_err()
        .to_string()
        .contains("busy"));
    assert!(!session.local_approved.load(Ordering::SeqCst));
    assert!(!local.snapshot().pairing_requests[0].approved_locally);
    rx.try_recv().unwrap();
    local.approve_pairing(&session.id).unwrap();
    assert!(session.local_approved.load(Ordering::SeqCst));
    assert!(local.snapshot().pairing_requests[0].approved_locally);
    // Retrying an already recorded approval does not add duplicate wire frames.
    local.approve_pairing(&session.id).unwrap();
    assert_eq!(rx.len(), 32);
    local.reject_pairing(&session.id).unwrap();
    assert!(lock(&local.state).sessions.is_empty());
    assert!(local.snapshot().pairing_requests.is_empty());
    assert!(local
        .snapshot()
        .peers
        .iter()
        .all(|p| !p.online && !p.paired));
    local.stop();
}

#[test]
fn stale_request_cannot_approve_or_reject_a_different_session() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let (peer_id, session, _) = queued_pairing(&local);
    let stale_id = "cc".repeat(32);
    lock(&local.state).snapshot.pairing_requests[0].id = stale_id.clone();
    assert!(local.approve_pairing(&stale_id).is_err());
    assert!(local.reject_pairing(&stale_id).is_err());
    assert!(!session.local_approved.load(Ordering::SeqCst));
    assert_eq!(lock(&local.state).sessions[&peer_id].id, session.id);
    assert_eq!(local.snapshot().pairing_requests[0].id, stale_id);
    session.local_approved.store(true, Ordering::SeqCst);
    session.remote_approved.store(true, Ordering::SeqCst);
    assert!(local.complete_pairing(&peer_id, &session).is_err());
    assert!(lock(&local.state).trusted.is_empty());
    assert!(!local.snapshot().peers[0].paired);
    local.stop();
}

#[test]
fn pending_revocation_invalidates_pairing_before_transport_cleanup() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let (peer_id, session, _rx) = queued_pairing(&local);
    session.local_approved.store(true, Ordering::SeqCst);
    session.remote_approved.store(true, Ordering::SeqCst);
    // All rejection/unpair paths use this lock boundary before their later
    // transport cleanup. Keep the exact old session live to exercise the gap.
    Engine::invalidate_pairing(&mut lock(&local.state), &peer_id, &session);
    assert!(lock(&local.state).sessions.contains_key(&peer_id));
    assert!(local.complete_pairing(&peer_id, &session).is_err());
    assert!(!session.authorized.load(Ordering::SeqCst));
    assert!(lock(&local.state).trusted.is_empty());
    assert!(!local.snapshot().peers[0].paired);
    assert!(!root.path().join("Local/state/trusted.json").exists());
    local.stop();
}

#[test]
fn stopping_before_hello_readiness_returns_an_error_and_leaves_no_session() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let runtime = runtime();
    let identity = Identity::load(&root.path().join("raw-peer")).unwrap();
    let (seen, hello_seen) = oneshot::channel();
    let (address, server) = controlled(&runtime, identity, |mut wire, _| async move {
        protocol::read_frame_skipping_announcements(&mut wire)
            .await
            .unwrap();
        seen.send(()).unwrap();
        tokio::time::sleep(Duration::from_secs(3)).await;
    });
    runtime.block_on(async {
        let connection = tokio::spawn(local.clone().connect_async(address, None));
        hello_seen.await.unwrap();
        local.stop();
        let result = tokio::time::timeout(Duration::from_secs(2), connection)
            .await
            .unwrap()
            .unwrap();
        assert!(result.is_err());
        assert!(lock(&local.state).sessions.is_empty());
        assert!(local.snapshot().pairing_requests.is_empty());
        server.abort();
        let _ = server.await;
    });
}

#[test]
fn a_session_over_a_non_ip_stream_pairs_and_talks_without_learning_an_address() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let bid = b.snapshot().local_device.id;
    let (a_end, b_end) = tokio::io::duplex(64 * 1024);
    b.runtime.spawn({
        let b = b.clone();
        async move {
            let stream = TlsAcceptor::from(b.identity.server().unwrap())
                .accept(b_end)
                .await
                .unwrap();
            b.run_session(TlsStream::Server(stream), Link::Memory, None, None)
                .await
        }
    });
    let (ready, receipt) = oneshot::channel();
    a.runtime.spawn({
        let a = a.clone();
        async move {
            let stream = TlsConnector::from(a.identity.client().unwrap())
                .connect("oneconnect.local".try_into().unwrap(), a_end)
                .await
                .unwrap();
            a.run_session(TlsStream::Client(stream), Link::Memory, Some(ready), None)
                .await
        }
    });
    let receipt = a.runtime.block_on(receipt).unwrap().unwrap();
    assert_eq!(receipt.peer_id, bid);
    until(|| a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1);
    for e in [&a, &b] {
        let request = e.snapshot().pairing_requests[0].id.clone();
        e.approve_pairing(&request).unwrap();
    }
    until(|| {
        [&a, &b]
            .iter()
            .all(|e| e.snapshot().peers.iter().any(|p| p.paired && p.online))
    });
    let seen = a
        .snapshot()
        .peers
        .into_iter()
        .find(|p| p.id == bid)
        .unwrap();
    assert_eq!(seen.via.as_deref(), Some("memory"));
    // Nothing to dial again: only IP links teach an address.
    assert!(seen.address.is_empty() && seen.addresses.is_empty());
    a.send_text(&bid, "over any stream", "text").unwrap();
    until(|| {
        b.snapshot()
            .received_messages()
            .iter()
            .any(|m| m.text == "over any stream")
    });
    a.stop();
    b.stop();
}
