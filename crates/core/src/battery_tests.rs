// SPDX-License-Identifier: GPL-3.0-only
//! Battery privacy and freshness without sockets or external platform providers.
use super::*;

fn status(level: u8, charging: bool) -> BatteryStatus {
    BatteryStatus { level, charging }
}
fn fixture() -> (State, Arc<Session>) {
    let peer = Peer {
        id: "peer".into(),
        name: "Test device".into(),
        platform: "test".into(),
        device_type: "unknown".into(),
        address: "127.0.0.1:53317".into(),
        paired: true,
        online: true,
        last_seen: 1,
        permissions: PeerPermissions::default(),
        battery: None,
        ..Peer::unpaired("", "", "", "unknown", "")
    };
    let (tx, _) = mpsc::channel(32);
    let session = Session::new(
        "session".into(),
        Instant::now() + PAIRING_TIMEOUT,
        tx,
        true,
        Duration::from_secs(5),
    );
    for approval in [
        &session.authorized,
        &session.local_approved,
        &session.remote_approved,
    ] {
        approval.store(true, Ordering::SeqCst);
    }
    let session = Arc::new(session);
    (
        State {
            invitation: None,
            snapshot: Snapshot {
                invitation_match: None,
                local_device: LocalDevice {
                    id: "local".into(),
                    name: "Local".into(),
                    platform: "test".into(),
                    device_type: "unknown".into(),
                    port: 53318,
                },
                peers: vec![peer.clone()],
                pairing_requests: vec![],
                transfers: vec![],
                messages: vec![],
                discovery_running: false,
                receive_directory: String::new(),
                local_battery: Some(status(67, false)),
                shared_items: vec![],
                libraries: vec![],
                media: vec![],
                grant_requests: vec![],
                history_retention_days: 0,
                groups: vec![],
                guest_until: None,
                file_offers: vec![],
                actions: vec![],
                statuses: vec![],
                channels: vec![],
            },
            trusted: BTreeMap::from([("peer".into(), peer)]),
            sessions: HashMap::from([("peer".into(), session.clone())]),
            standby: HashMap::new(),
            battery_received: HashMap::new(),
            local_battery_received: Some(Instant::now()),
            local_media: None,
            local_status: None,
            local_channels: BTreeMap::new(),
            channel_inbox: vec![],
            media_commands: vec![],
            lock_requests: vec![],
            optional_features: vec![],
            open_requests: vec![],
            profile_revision: 1,
            revision: 0,
            grants_revision: 1,
            peer_grants_revision: HashMap::new(),
            grant_requested: HashMap::new(),
            pending_offers: HashMap::new(),
            accepted_offers: HashMap::new(),
            resume_from: HashMap::new(),
            folders_in: HashMap::new(),
            guest_until: None,
            sends: vec![],
            outbox: vec![],
        },
        session,
    )
}
fn engine(root: &Path) -> Engine {
    let (state, _) = fixture();
    let material = create_identity().unwrap();
    Engine {
        config: EngineConfig {
            storage_dir: root.to_path_buf(),
            receive_dir: root.join("received"),
            ..Default::default()
        },
        identity: Identity::from_material(material.certificate_der, material.private_key_pkcs8)
            .unwrap(),
        state: StateLock::new(state),
        runtime: Arc::new(EngineRuntime(Some(
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap(),
        ))),
        tasks: Mutex::new(vec![]),
        stopped: AtomicBool::new(false),
        dual_links: AtomicBool::new(true),
        mdns: Mutex::new(None),
        reconnect_now: Arc::new(tokio::sync::Notify::new()),
        reconnect_check: Arc::new(tokio::sync::Notify::new()),
        beacon_now: Arc::new(tokio::sync::Notify::new()),
        media_commands_ready: Arc::new(tokio::sync::Notify::new()),
        actions_ready: Arc::new(tokio::sync::Notify::new()),
        channel_ready: Arc::new(tokio::sync::Notify::new()),
        trust_changed: Arc::new(tokio::sync::Notify::new()),
        trust_dirty: AtomicBool::new(false),
        history_saved: Mutex::new(history::Stored::default()),
    }
}
fn value(frame: Option<Frame>) -> Option<Option<BatteryStatus>> {
    match frame {
        None => None,
        Some(Frame::Control(Control::Battery { status })) => Some(status),
        _ => panic!("Expected battery frame"),
    }
}

#[test]
fn legacy_permissions_require_new_battery_opt_in() {
    for raw in ["{}", r#"{"receiveFiles":true,"receiveText":true}"#] {
        let permissions: PeerPermissions = serde_json::from_str(raw).unwrap();
        assert!(!permissions.share_battery);
    }
    assert!(!PeerPermissions::default().share_battery);
    assert!(
        serde_json::from_str::<PeerPermissions>(r#"{"shareBattery":true}"#)
            .unwrap()
            .share_battery
    );
}

#[test]
fn battery_never_discloses_to_unpaired_offline_or_unapproved_sessions() {
    let (mut state, session) = fixture();
    let instant = Instant::now();
    let mut dispatch = BatteryDispatch::default();
    assert_eq!(
        value(dispatch.prepare(&mut state, "peer", &session, instant).0),
        None
    );
    state
        .trusted
        .get_mut("peer")
        .unwrap()
        .permissions
        .share_battery = true;
    session.authorized.store(false, Ordering::SeqCst);
    assert_eq!(
        value(dispatch.prepare(&mut state, "peer", &session, instant).0),
        None
    );
    session.authorized.store(true, Ordering::SeqCst);
    state.snapshot.peers[0].online = false;
    assert_eq!(
        value(dispatch.prepare(&mut state, "peer", &session, instant).0),
        None
    );
    state.snapshot.peers[0].online = true;
    state.trusted.get_mut("peer").unwrap().paired = false;
    assert_eq!(
        value(dispatch.prepare(&mut state, "peer", &session, instant).0),
        None
    );
    state.trusted.get_mut("peer").unwrap().paired = true;
    state.sessions.clear();
    assert_eq!(
        value(dispatch.prepare(&mut state, "peer", &session, instant).0),
        None
    );
}

#[test]
fn latest_reading_is_coalesced_and_unchanged_reading_refreshes_after_thirty_seconds() {
    let (mut state, session) = fixture();
    state
        .trusted
        .get_mut("peer")
        .unwrap()
        .permissions
        .share_battery = true;
    let instant = Instant::now();
    let mut dispatch = BatteryDispatch::default();
    assert_eq!(
        value(dispatch.prepare(&mut state, "peer", &session, instant).0),
        Some(Some(status(67, false)))
    );
    state.snapshot.local_battery = Some(status(66, false));
    let pending = dispatch.prepare(
        &mut state,
        "peer",
        &session,
        instant + Duration::from_secs(1),
    );
    assert!(pending.0.is_none());
    assert_eq!(pending.1, Duration::from_secs(1));
    state.snapshot.local_battery = Some(status(65, true));
    assert_eq!(
        value(
            dispatch
                .prepare(
                    &mut state,
                    "peer",
                    &session,
                    instant + Duration::from_secs(2)
                )
                .0
        ),
        Some(Some(status(65, true)))
    );
    assert!(dispatch
        .prepare(
            &mut state,
            "peer",
            &session,
            instant + Duration::from_secs(31)
        )
        .0
        .is_none());
    assert_eq!(
        value(
            dispatch
                .prepare(
                    &mut state,
                    "peer",
                    &session,
                    instant + Duration::from_secs(32)
                )
                .0
        ),
        Some(Some(status(65, true)))
    );
}

#[test]
fn stopped_provider_expires_at_writer_dispatch_without_a_snapshot_poll() {
    let (mut state, session) = fixture();
    state
        .trusted
        .get_mut("peer")
        .unwrap()
        .permissions
        .share_battery = true;
    let instant = state.local_battery_received.unwrap();
    let mut dispatch = BatteryDispatch::default();
    for seconds in [0, 30, 60] {
        assert_eq!(
            value(
                dispatch
                    .prepare(
                        &mut state,
                        "peer",
                        &session,
                        instant + Duration::from_secs(seconds)
                    )
                    .0
            ),
            Some(Some(status(67, false)))
        );
    }
    assert_eq!(
        value(
            dispatch
                .prepare(
                    &mut state,
                    "peer",
                    &session,
                    instant + LOCAL_BATTERY_FRESHNESS
                )
                .0
        ),
        Some(None)
    );
    assert!(state.snapshot.local_battery.is_none());
    assert!(state.local_battery_received.is_none());
    assert!(session.authorized.load(Ordering::SeqCst));
    assert!(state.snapshot.peers[0].online);
    assert!(dispatch
        .prepare(
            &mut state,
            "peer",
            &session,
            instant + Duration::from_secs(120)
        )
        .0
        .is_none());
}

#[test]
fn successful_unchanged_provider_read_refreshes_freshness_and_none_clears_it() {
    let (mut state, session) = fixture();
    state
        .trusted
        .get_mut("peer")
        .unwrap()
        .permissions
        .share_battery = true;
    let instant = state.local_battery_received.unwrap();
    let mut dispatch = BatteryDispatch::default();
    assert!(dispatch
        .prepare(&mut state, "peer", &session, instant)
        .0
        .is_some());
    let refreshed = instant + Duration::from_secs(61);
    Engine::record_local_battery(&mut state, Some(status(67, false)), refreshed);
    assert_eq!(state.local_battery_received, Some(refreshed));
    // Ninety seconds since the first provider read does not expire the newer
    // unchanged read. Provider timestamps use this process's monotonic clock.
    assert_eq!(
        value(
            dispatch
                .prepare(
                    &mut state,
                    "peer",
                    &session,
                    instant + LOCAL_BATTERY_FRESHNESS
                )
                .0
        ),
        Some(Some(status(67, false)))
    );
    // The cache deadline falls one second after a normal heartbeat. The writer
    // must wake at that deadline instead of retaining the old read to 180s.
    let near_expiry = instant + Duration::from_secs(150);
    let pending = dispatch.prepare(&mut state, "peer", &session, near_expiry);
    assert_eq!(value(pending.0), Some(Some(status(67, false))));
    assert_eq!(pending.1, Duration::from_secs(1));
    let withdrawn = near_expiry + Duration::from_millis(500);
    Engine::record_local_battery(&mut state, None, withdrawn);
    assert!(state.local_battery_received.is_none());
    assert_eq!(
        value(dispatch.prepare(&mut state, "peer", &session, withdrawn).0),
        Some(None)
    );
}

#[test]
fn revocation_discards_pending_status_and_withdrawal_bypasses_rate_limit() {
    let (mut state, session) = fixture();
    state
        .trusted
        .get_mut("peer")
        .unwrap()
        .permissions
        .share_battery = true;
    let instant = Instant::now();
    let mut dispatch = BatteryDispatch::default();
    assert!(dispatch
        .prepare(&mut state, "peer", &session, instant)
        .0
        .is_some());
    // This newer reading is pending when the saved grant is revoked.
    state.snapshot.local_battery = Some(status(98, true));
    state
        .trusted
        .get_mut("peer")
        .unwrap()
        .permissions
        .share_battery = false;
    assert_eq!(
        value(dispatch.prepare(&mut state, "peer", &session, instant).0),
        Some(None)
    );
    assert_eq!(
        value(
            dispatch
                .prepare(&mut state, "peer", &session, instant + BATTERY_HEARTBEAT)
                .0
        ),
        None
    );
    // An absent provider reading also withdraws immediately while still allowed.
    state
        .trusted
        .get_mut("peer")
        .unwrap()
        .permissions
        .share_battery = true;
    assert_eq!(
        value(
            dispatch
                .prepare(
                    &mut state,
                    "peer",
                    &session,
                    instant + BATTERY_UPDATE_INTERVAL
                )
                .0
        ),
        Some(Some(status(98, true)))
    );
    state.snapshot.local_battery = None;
    assert_eq!(
        value(
            dispatch
                .prepare(
                    &mut state,
                    "peer",
                    &session,
                    instant + BATTERY_UPDATE_INTERVAL
                )
                .0
        ),
        Some(None)
    );
}

#[test]
fn received_battery_uses_local_timestamp_and_expires_even_if_session_stays_online() {
    let (mut state, session) = fixture();
    let instant = Instant::now();
    Engine::record_battery(
        &mut state,
        "peer",
        &session,
        Some(status(12, true)),
        instant,
        1234,
    )
    .unwrap();
    assert_eq!(
        state.snapshot.peers[0].battery,
        Some(RemoteBattery {
            level: 12,
            charging: true,
            updated_at: 1234,
        })
    );
    Engine::expire_batteries(&mut state, instant + Duration::from_secs(119));
    assert!(state.snapshot.peers[0].battery.is_some());
    Engine::expire_batteries(&mut state, instant + BATTERY_FRESHNESS);
    assert!(state.snapshot.peers[0].battery.is_none());
    assert!(state.battery_received.is_empty());
    assert!(state.snapshot.peers[0].online);
}

#[test]
fn invalid_or_unauthorized_reading_cannot_change_remote_state() {
    let (mut state, session) = fixture();
    let instant = Instant::now();
    assert!(Engine::record_battery(
        &mut state,
        "peer",
        &session,
        Some(status(101, false)),
        instant,
        1,
    )
    .is_err());
    session.authorized.store(false, Ordering::SeqCst);
    assert!(Engine::record_battery(
        &mut state,
        "peer",
        &session,
        Some(status(90, false)),
        instant,
        1,
    )
    .is_err());
    session.authorized.store(true, Ordering::SeqCst);
    state.sessions.clear();
    assert!(Engine::record_battery(
        &mut state,
        "peer",
        &session,
        Some(status(90, false)),
        instant,
        1,
    )
    .is_err());
    assert!(state.snapshot.peers[0].battery.is_none());
    assert!(state.battery_received.is_empty());
}

#[test]
fn trust_record_stores_grant_but_never_runtime_battery_reading() {
    let (mut state, _) = fixture();
    let peer = state.trusted.get_mut("peer").unwrap();
    peer.permissions.share_battery = true;
    peer.battery = Some(RemoteBattery {
        level: 5,
        charging: false,
        updated_at: 100,
    });
    let encoded = Engine::encode_trust(&state.trusted).unwrap();
    let value: serde_json::Value = serde_json::from_slice(&encoded).unwrap();
    assert!(value["peer"].get("battery").is_none());
    assert_eq!(value["peer"]["permissions"]["shareBattery"], true);
    let reloaded: BTreeMap<String, Peer> = serde_json::from_slice(&encoded).unwrap();
    assert!(reloaded["peer"].battery.is_none());
}

#[test]
fn failed_grant_persistence_keeps_previous_disclosure_policy() {
    let root = tempfile::tempdir().unwrap();
    let engine = engine(root.path());
    // Fixture represents a previously saved grant. The next write is forced to
    // fail before the candidate permission can replace this runtime state.
    {
        let mut state = lock(&engine.state);
        state
            .trusted
            .get_mut("peer")
            .unwrap()
            .permissions
            .share_battery = true;
        state.snapshot.peers[0].permissions.share_battery = true;
    }
    std::fs::create_dir(root.path().join("trusted.json")).unwrap();
    assert!(engine.set_permission("peer", "battery", "block").is_err());
    assert!(engine.snapshot().peers[0].permissions.share_battery);
    assert!(
        lock(&engine.state).trusted["peer"]
            .permissions
            .share_battery
    );
}

#[test]
fn offline_battery_grant_is_saved_and_local_status_validates_before_mutation() {
    let root = tempfile::tempdir().unwrap();
    let engine = engine(root.path());
    lock(&engine.state).sessions.clear();
    lock(&engine.state).snapshot.peers[0].online = false;
    engine.set_permission("peer", "battery", "allow").unwrap();
    let saved: BTreeMap<String, Peer> =
        serde_json::from_slice(&std::fs::read(root.path().join("trusted.json")).unwrap()).unwrap();
    assert!(saved["peer"].permissions.share_battery);
    assert!(engine
        .update_local_battery(Some(status(101, true)))
        .is_err());
    assert_eq!(engine.snapshot().local_battery, Some(status(67, false)));
    for level in [0, 100] {
        engine
            .update_local_battery(Some(status(level, true)))
            .unwrap();
        assert_eq!(engine.snapshot().local_battery, Some(status(level, true)));
    }
    engine.update_local_battery(None).unwrap();
    assert_eq!(engine.snapshot().local_battery, None);
}

#[test]
fn local_provider_validation_and_stopped_engine_do_not_need_a_live_session() {
    let root = tempfile::tempdir().unwrap();
    let engine = engine(root.path());
    assert!(engine
        .update_local_battery(Some(status(101, true)))
        .is_err());
    assert_eq!(engine.snapshot().local_battery, Some(status(67, false)));
    for level in [0, 100] {
        engine
            .update_local_battery(Some(status(level, true)))
            .unwrap();
        assert_eq!(engine.snapshot().local_battery, Some(status(level, true)));
    }
    let session = lock(&engine.state).sessions["peer"].clone();
    Engine::record_battery(
        &mut lock(&engine.state),
        "peer",
        &session,
        Some(status(50, true)),
        Instant::now(),
        1,
    )
    .unwrap();
    engine.stop();
    assert_eq!(engine.snapshot().local_battery, None);
    assert!(engine.snapshot().peers[0].battery.is_none());
    assert!(engine
        .update_local_battery(Some(status(50, false)))
        .is_err());
}

#[test]
fn disconnect_unpair_and_stop_clear_runtime_battery() {
    for action in ["disconnect", "unpair", "stop"] {
        let root = tempfile::tempdir().unwrap();
        let engine = engine(root.path());
        let session = lock(&engine.state).sessions["peer"].clone();
        Engine::record_battery(
            &mut lock(&engine.state),
            "peer",
            &session,
            Some(status(50, true)),
            Instant::now(),
            1,
        )
        .unwrap();
        match action {
            "disconnect" => engine.disconnect_session("session"),
            "unpair" => engine.unpair("peer").unwrap(),
            "stop" => engine.stop(),
            _ => unreachable!(),
        }
        assert!(engine.snapshot().peers[0].battery.is_none(), "{action}");
        assert!(lock(&engine.state).battery_received.is_empty(), "{action}");
        if action == "stop" {
            assert_eq!(engine.snapshot().local_battery, None);
            assert!(engine
                .update_local_battery(Some(status(50, false)))
                .is_err());
        }
    }
}

#[test]
fn battery_wire_schema_has_no_remote_timestamp_and_protocol_is_version_five() {
    assert_eq!(protocol::VERSION, 5);
    let frame = Control::Battery {
        status: Some(status(0, true)),
    };
    let encoded = serde_json::to_value(frame).unwrap();
    assert_eq!(
        encoded,
        serde_json::json!({"type":"battery","status":{"level":0,"charging":true}})
    );
    for raw in [
        r#"{"type":"battery","status":{"level":50,"charging":true,"updatedAt":900}}"#,
        r#"{"type":"battery","status":{"level":256,"charging":false}}"#,
        r#"{"type":"battery","status":{"level":-1,"charging":false}}"#,
    ] {
        assert!(serde_json::from_str::<Control>(raw).is_err());
    }
}
