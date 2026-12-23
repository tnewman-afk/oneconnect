// SPDX-License-Identifier: GPL-3.0-only
//! Real-time targets from the redesign plan, measured on loopback peers.
use super::*;

fn config(root: &Path, name: &str, port: u16) -> EngineConfig {
    EngineConfig {
        storage_dir: root.join(name).join("state"),
        receive_dir: root.join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        port,
        ..Default::default()
    }
}
fn engine(root: &Path, name: &str) -> Arc<Engine> {
    Engine::start(config(root, name, 0)).unwrap()
}
fn until(limit: Duration, mut predicate: impl FnMut() -> bool) -> Duration {
    let started = Instant::now();
    while !predicate() {
        assert!(
            started.elapsed() < limit,
            "State did not settle within {limit:?}"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    started.elapsed()
}
fn address(engine: &Engine) -> String {
    format!("127.0.0.1:{}", engine.snapshot().local_device.port)
}
fn pair(a: &Arc<Engine>, b: &Arc<Engine>) {
    a.connect(&address(b)).unwrap();
    until(Duration::from_secs(5), || {
        a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1
    });
    let ar = a.snapshot().pairing_requests[0].clone();
    let br = b.snapshot().pairing_requests[0].clone();
    a.approve_pairing(&ar.id).unwrap();
    b.approve_pairing(&br.id).unwrap();
    until(Duration::from_secs(5), || {
        a.snapshot().peers.iter().any(|p| p.paired && p.online)
            && b.snapshot().peers.iter().any(|p| p.paired && p.online)
    });
}
fn peer(engine: &Engine, id: &str) -> Peer {
    engine
        .snapshot()
        .peers
        .into_iter()
        .find(|p| p.id == id)
        .unwrap()
}
/// A block of ports below the ephemeral range, free right now.
fn free_ports(count: u16) -> u16 {
    let seed = u16::from_le_bytes(uuid::Uuid::new_v4().as_bytes()[..2].try_into().unwrap());
    (0..500)
        .map(|attempt| 30_000 + (seed.wrapping_add(attempt * 41) % 9_000))
        .find(|base| {
            (0..count)
                .all(|offset| std::net::TcpListener::bind(("127.0.0.1", base + offset)).is_ok())
        })
        .expect("a free port block")
}

#[test]
fn subscribers_wake_on_each_change_with_ordered_revisions() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let (revision, snapshot, mut changes) = a.subscribe();
    assert_eq!(snapshot.local_device.name, "A");
    a.rename_local("Renamed").unwrap();
    let woke = a
        .runtime
        .block_on(async { tokio::time::timeout(Duration::from_secs(1), changes.changed()).await });
    assert!(woke.is_ok());
    let (next, snapshot) = a.snapshot_with_revision();
    assert!(next > revision);
    assert_eq!(snapshot.local_device.name, "Renamed");
    // Reading state and bookkeeping are not changes.
    let _ = a.snapshot();
    assert_eq!(a.revision(), next);
    assert_eq!(a.wait_for_change(next, Duration::from_millis(50)), next);
    a.stop();
}

#[test]
fn events_turn_one_snapshot_into_the_next() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let (_, mut mirror, _) = a.subscribe();
    let before = mirror.clone();
    pair(&a, &b);
    a.send_text(&b.snapshot().local_device.id, "hello", "text")
        .unwrap();
    a.rename_local("A2").unwrap();
    let after = a.snapshot();
    let events = events::diff(&before, &after);
    assert!(events
        .iter()
        .any(|e| matches!(e, EngineEvent::Peer { peer } if peer.paired)));
    assert!(events
        .iter()
        .any(|e| matches!(e, EngineEvent::LocalDevice { device } if device.name == "A2")));
    events::apply(&mut mirror, &events);
    assert_eq!(mirror, after);
    // Removals apply too.
    let mut fewer = after.clone();
    fewer.peers.clear();
    fewer.messages.clear();
    let mut replay = after.clone();
    events::apply(&mut replay, &events::diff(&after, &fewer));
    assert_eq!(replay, fewer);
    assert!(events::diff(&after, &after).is_empty());
    a.stop();
    b.stop();
}

#[test]
fn grants_reach_the_other_device_at_once_and_revocation_is_enforced_first() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    pair(&a, &b);
    until(Duration::from_secs(2), || {
        peer(&b, &aid).grants_from_peer.is_some()
    });
    let started = Instant::now();
    a.set_permission(&bid, "battery", "allow").unwrap();
    until(Duration::from_millis(300), || {
        peer(&b, &aid)
            .grants_from_peer
            .is_some_and(|g| g.iter().any(|f| f == "battery"))
    });
    a.set_permission(&bid, "text", "block").unwrap();
    // Enforced locally before the peer hears about it.
    b.send_text(&aid, "after revocation", "text").unwrap();
    until(Duration::from_millis(300), || {
        peer(&b, &aid)
            .grants_from_peer
            .is_some_and(|g| !g.iter().any(|f| f == "text"))
    });
    assert!(started.elapsed() < Duration::from_secs(1));
    std::thread::sleep(Duration::from_millis(100));
    assert!(a.snapshot().received_messages().is_empty());
    assert!(peer(&b, &aid)
        .capabilities
        .is_some_and(|c| c.contains_key("files") && c.contains_key("receipts")));
    a.stop();
    b.stop();
}

#[test]
fn asking_for_access_reaches_the_owner_who_answers_it() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    pair(&a, &b);
    a.request_grant(&bid, "library").unwrap();
    until(Duration::from_millis(300), || {
        b.snapshot()
            .grant_requests
            .iter()
            .any(|r| r.peer_id == aid && r.feature == "library")
    });
    // A repeat within a minute does not nag.
    a.request_grant(&bid, "library").unwrap();
    a.request_grant(&bid, "media").unwrap();
    until(Duration::from_millis(300), || {
        b.snapshot().grant_requests.len() == 2
    });
    assert!(a.request_grant(&bid, "shell").is_err());
    let media = b
        .snapshot()
        .grant_requests
        .into_iter()
        .find(|r| r.feature == "media")
        .unwrap();
    b.dismiss_grant_request(&media.id).unwrap();
    b.set_permission(&aid, "library", "allow").unwrap();
    assert!(b.snapshot().grant_requests.is_empty());
    until(Duration::from_millis(300), || {
        peer(&a, &bid)
            .grants_from_peer
            .is_some_and(|g| g.iter().any(|f| f == "library"))
    });
    a.stop();
    b.stop();
}

#[test]
fn sent_text_is_kept_with_delivery_and_open_receipts() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let bid = b.snapshot().local_device.id;
    pair(&a, &b);
    let id = a.send_text(&bid, "https://example.com", "link").unwrap();
    let delivery = |engine: &Engine| {
        engine
            .snapshot()
            .messages
            .into_iter()
            .find(|m| m.id == id)
            .and_then(|m| m.delivery)
    };
    until(Duration::from_millis(150), || {
        delivery(&a).as_deref() == Some("delivered")
    });
    b.mark_opened(&id).unwrap();
    until(Duration::from_millis(300), || {
        delivery(&a).as_deref() == Some("opened")
    });
    let sent = a
        .snapshot()
        .messages
        .into_iter()
        .find(|m| m.id == id)
        .unwrap();
    assert_eq!(sent.direction, "send");
    assert!(a.snapshot().received_messages().is_empty());
    // Clipboard sync is not history.
    a.set_permission(&bid, "clipboard", "allow").unwrap();
    a.send_text(&bid, "copied", "clipboardSync").unwrap();
    assert_eq!(a.snapshot().messages.len(), 1);
    a.stop();
    b.stop();
}

#[test]
fn test_connection_measures_round_trip_time() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let bid = b.snapshot().local_device.id;
    pair(&a, &b);
    a.test_connection(&bid).unwrap();
    until(Duration::from_secs(1), || peer(&a, &bid).rtt_ms.is_some());
    assert_eq!(peer(&a, &bid).via.as_deref(), Some("lan"));
    assert!(a.test_connection("unknown").is_err());
    a.stop();
    b.stop();
}

#[test]
fn stopping_reader_waits_for_the_goodbye_writer_and_ignores_pending_frames() {
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Stopping");
    local.stop();
    let (tx, mut received) = mpsc::channel(8);
    let session = Arc::new(Session::new(
        "stopping".into(),
        Instant::now() + Duration::from_secs(5),
        tx,
        false,
        Duration::from_secs(5),
    ));
    session.authorized.store(true, Ordering::SeqCst);
    local.runtime.block_on(async {
        let (read, mut write) = tokio::io::duplex(1024);
        protocol::write_frame(&mut write, Frame::Control(Control::Ping { nonce: 1 })).await.unwrap();
        let reader = local.read_session(read, "peer", session.clone());
        tokio::pin!(reader);
        tokio::select! {
            result = &mut reader => panic!("Reader must not abort the pending goodbye writer: {result:?}"),
            _ = tokio::time::sleep(Duration::from_millis(25)) => {}
        }
        assert!(!session.bye_written.load(Ordering::SeqCst));
        assert!(received.try_recv().is_err(), "Stopped engine must ignore the ping");
        session.bye_written.store(true, Ordering::SeqCst);
        drop(write);
        assert!(tokio::time::timeout(Duration::from_secs(1), reader).await.unwrap().is_err());
    });
}

#[test]
fn a_goodbye_shows_why_a_device_left_within_a_second() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let bid = b.snapshot().local_device.id;
    pair(&a, &b);
    b.stop_with_reason("paused");
    let elapsed = until(Duration::from_secs(1), || !peer(&a, &bid).online);
    assert!(elapsed < Duration::from_secs(1));
    assert_eq!(peer(&a, &bid).presence, Presence::Paused);
    a.stop();
}

#[test]
fn a_silent_device_goes_offline_after_three_missed_pings() {
    // A scripted peer completes pairing, then never answers again.
    let root = tempfile::tempdir().unwrap();
    let local = engine(root.path(), "Local");
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let material = create_identity().unwrap();
    let identity =
        Identity::from_material(material.certificate_der, material.private_key_pkcs8).unwrap();
    let peer_id = identity.id.clone();
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    let silent = runtime.spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let mut wire = TlsAcceptor::from(identity.server().unwrap())
            .accept(stream)
            .await
            .unwrap();
        protocol::write_frame(
            &mut wire,
            Frame::Control(Control::Hello {
                version: protocol::VERSION,
                id: identity.id,
                name: "Silent".into(),
                platform: "test".into(),
                device_type: "desktop".into(),
                port: 1,
                paired: false,
                guest: false,
                invitation: None,
            }),
        )
        .await
        .unwrap();
        // Keep the socket open and read nothing.
        tokio::time::sleep(Duration::from_secs(60)).await;
        drop(wire);
    });
    local.connect(&format!("127.0.0.1:{port}")).unwrap();
    assert!(peer(&local, &peer_id).online);
    // PC to PC: 5 s pings, three missed plus slack.
    let elapsed = until(Duration::from_secs(25), || !peer(&local, &peer_id).online);
    assert!(elapsed >= Duration::from_secs(14), "{elapsed:?}");
    assert_eq!(peer(&local, &peer_id).presence, Presence::Offline);
    silent.abort();
    local.stop();
}

#[test]
fn a_phone_leaves_the_pinging_to_the_computer() {
    assert!(answers_only("phone", "desktop") && answers_only("tablet", "laptop"));
    assert!(!answers_only("desktop", "phone") && !answers_only("laptop", "desktop"));
    // Two phones both ping: neither has a charger to count on.
    assert!(!answers_only("phone", "tablet"));
}

#[test]
fn a_restarted_device_reconnects_within_three_seconds_without_discovery() {
    let root = tempfile::tempdir().unwrap();
    let ports = free_ports(2);
    let names = [("A", ports), ("B", ports + 1)];
    let mut engines: Vec<Arc<Engine>> = names
        .iter()
        .map(|(name, port)| Engine::start(config(root.path(), name, *port)).unwrap())
        .collect();
    let ids: Vec<String> = engines
        .iter()
        .map(|e| e.snapshot().local_device.id)
        .collect();
    pair(&engines[0], &engines[1]);
    // Restart each side in turn: both dial, so the identity order is moot.
    for leave in [0, 1] {
        let stay = 1 - leave;
        engines[leave].stop();
        until(Duration::from_secs(2), || {
            !peer(&engines[stay], &ids[leave]).online
        });
        std::thread::sleep(Duration::from_millis(50));
        let started = Instant::now();
        let (name, port) = names[leave];
        engines[leave] = Engine::start(config(root.path(), name, port)).unwrap();
        let settled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            until(Duration::from_secs(3), || {
                peer(&engines[stay], &ids[leave]).online && peer(&engines[leave], &ids[stay]).online
            })
        }));
        assert!(
            settled.is_ok(),
            "restart of {name}: stay sees {:?}; restarted sees {:?}",
            peer(&engines[stay], &ids[leave]),
            peer(&engines[leave], &ids[stay])
        );
        assert!(started.elapsed() < Duration::from_secs(3));
        assert!(engines[leave].snapshot().pairing_requests.is_empty());
    }
    for engine in engines {
        engine.stop();
    }
}

#[test]
fn a_dropped_link_is_dialed_again_at_once_while_both_devices_stay_up() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let (a_id, b_id) = (a.snapshot().local_device.id, b.snapshot().local_device.id);
    // Let the reconnect loops settle into their idle wait first.
    std::thread::sleep(Duration::from_millis(700));
    let session = lock(&a.state).sessions.get(&b_id).cloned().unwrap();
    let first = session.id.clone();
    for handle in lock(&session.abort).drain(..) {
        handle.abort();
    }
    let elapsed = until(Duration::from_secs(5), || {
        let current = lock(&a.state).sessions.get(&b_id).map(|s| s.id.clone());
        current.is_some_and(|id| id != first) && peer(&a, &b_id).online && peer(&b, &a_id).online
    });
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    a.stop();
    b.stop();
}

#[test]
fn pairing_completes_when_the_other_device_finishes_first() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    a.connect(&address(&b)).unwrap();
    until(Duration::from_secs(5), || {
        a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1
    });
    let (aid, bid) = (a.identity.id.clone(), b.identity.id.clone());
    let request = a.snapshot().pairing_requests[0].id.clone();
    a.approve_pairing(&request).unwrap();
    let session = lock(&b.state).sessions[&aid].clone();
    until(Duration::from_secs(5), || {
        session.remote_approved.load(Ordering::SeqCst)
    });
    // B's approval is recorded and sent, but B hasn't finished pairing yet
    // when A is done and already introduces itself.
    session.local_approved.store(true, Ordering::SeqCst);
    session
        .tx
        .try_send(Frame::Control(Control::PairApprove {
            session: session.id.clone(),
        }))
        .unwrap();
    until(Duration::from_secs(5), || {
        peer(&a, &bid).paired && peer(&b, &aid).paired && peer(&b, &aid).capabilities.is_some()
    });
    assert!(peer(&a, &bid).online && peer(&b, &aid).online);
    a.stop();
    b.stop();
}

#[test]
fn a_forgotten_device_hears_it_and_does_not_ask_to_pair_again() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let (aid, bid) = (a.identity.id.clone(), b.identity.id.clone());
    a.unpair(&bid).unwrap();
    assert!(!peer(&a, &bid).online && !peer(&a, &bid).paired);
    until(Duration::from_secs(1), || {
        !peer(&b, &aid).paired && !peer(&b, &aid).online
    });
    // Long enough for the immediate redial a dropped link gets.
    std::thread::sleep(Duration::from_millis(1500));
    for engine in [&a, &b] {
        assert!(engine.snapshot().pairing_requests.is_empty());
        assert!(engine.snapshot().peers.iter().all(|p| !p.online));
    }
    a.stop();
    b.stop();
}

#[test]
fn a_device_forgotten_while_away_drops_the_pairing_without_a_prompt() {
    let root = tempfile::tempdir().unwrap();
    let port = free_ports(1);
    let a = Engine::start(config(root.path(), "A", port)).unwrap();
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let (aid, bid) = (a.identity.id.clone(), b.identity.id.clone());
    b.stop();
    drop(b);
    until(Duration::from_secs(5), || !peer(&a, &bid).online);
    a.unpair(&bid).unwrap();
    let b = engine(root.path(), "B");
    assert!(peer(&b, &aid).paired, "it has not heard yet");
    until(Duration::from_secs(5), || !peer(&b, &aid).paired);
    until(Duration::from_secs(1), || {
        a.snapshot().pairing_requests.is_empty() && !peer(&a, &bid).online
    });
    assert!(b.snapshot().pairing_requests.is_empty());
    // A person connecting still gets the prompt on both devices.
    b.connect(&address(&a)).unwrap();
    until(Duration::from_secs(5), || {
        a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1
    });
    // Declining reaches the other device as well.
    let request = a.snapshot().pairing_requests[0].id.clone();
    a.reject_pairing(&request).unwrap();
    until(Duration::from_secs(1), || {
        b.snapshot().pairing_requests.is_empty()
    });
    a.stop();
    b.stop();
}

#[test]
fn nothing_queued_reaches_a_device_after_it_is_forgotten() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let (aid, bid) = (a.identity.id.clone(), b.identity.id.clone());
    let session = lock(&a.state).sessions.get(&bid).cloned().unwrap();
    {
        // While the state is held the writer cannot send, so these stay queued.
        let state = lock(&a.state);
        for index in 0..8 {
            session
                .tx
                .try_send(Frame::Control(Control::Text {
                    id: uuid::Uuid::new_v4().to_string(),
                    text: format!("queued {index}"),
                    kind: "text".into(),
                }))
                .unwrap();
        }
        *lock(&session.last_word) = Some(Control::Unpair);
        drop(state);
    }
    a.unpair(&bid).unwrap();
    until(Duration::from_secs(1), || !peer(&b, &aid).paired);
    until(Duration::from_secs(1), || {
        session.reader_done.load(Ordering::SeqCst)
    });
    assert!(session.bye_written.load(Ordering::SeqCst));
    assert!(b.snapshot().received_messages().is_empty());
    a.stop();
    b.stop();
}

#[test]
fn phones_slow_down_further_than_pcs_when_a_device_stays_away() {
    assert_eq!(sync::backoff_limit("desktop"), sync::BACKOFF_LIMIT);
    assert_eq!(sync::backoff_limit("laptop"), sync::BACKOFF_LIMIT);
    assert_eq!(sync::backoff_limit("phone"), sync::MOBILE_BACKOFF_LIMIT);
    assert_eq!(sync::backoff_limit("tablet"), sync::MOBILE_BACKOFF_LIMIT);
}

#[test]
fn simultaneous_dials_settle_on_one_session_on_both_sides() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    pair(&a, &b);
    let session_ids =
        |engine: &Engine, peer: &str| lock(&engine.state).sessions.get(peer).map(|s| s.id.clone());
    for _ in 0..3 {
        let (aa, bb) = (a.clone(), b.clone());
        let (a_to_b, b_to_a) = (address(&b), address(&a));
        let one = std::thread::spawn(move || aa.connect(&a_to_b));
        let two = std::thread::spawn(move || bb.connect(&b_to_a));
        let _ = one.join();
        let _ = two.join();
        until(Duration::from_secs(3), || {
            let (x, y) = (session_ids(&a, &bid), session_ids(&b, &aid));
            x.is_some() && x == y && peer(&a, &bid).online && peer(&b, &aid).online
        });
    }
    let id = a.send_text(&bid, "still one session", "text").unwrap();
    until(Duration::from_secs(1), || {
        b.snapshot().received_messages().iter().any(|m| m.id == id)
    });
    a.stop();
    b.stop();
}

#[test]
fn beacons_label_nearby_devices_but_never_rename_paired_ones() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let bid = b.snapshot().local_device.id;
    pair(&a, &b);
    let from: SocketAddr = "192.168.1.9:50000".parse().unwrap();
    let beacon = |id: &str, name: &str| {
        serde_json::to_vec(&serde_json::json!({
            "oneconnect": 1, "id": id, "name": name, "platform": "android", "type": "phone", "port": 45454
        }))
        .unwrap()
    };
    a.beacon_received(&beacon(&bid, "Spoofed"), from);
    assert_eq!(peer(&a, &bid).name, "B");
    let nearby = "cd".repeat(32);
    a.beacon_received(&beacon(&nearby, "Tablet"), from);
    let found = peer(&a, &nearby);
    assert_eq!(found.address, "192.168.1.9:45454");
    assert_eq!(found.device_type, "phone");
    a.beacon_received(b"not json", from);
    a.beacon_received(&beacon("short", "Bad"), from);
    a.stop();
    b.stop();
}
