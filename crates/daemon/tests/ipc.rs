// SPDX-License-Identifier: GPL-3.0-only
use oneconnect_core::{Engine, EngineConfig};
use oneconnect_daemon::{Client, DaemonLock};
use serde_json::json;
use std::time::{Duration, Instant};

#[test]
fn same_user_ipc_round_trip_and_single_instance_lock() {
    let dir = tempfile::tempdir().unwrap();
    let storage = dir.path().join("state");
    let guard = DaemonLock::acquire(&storage).unwrap();
    assert!(DaemonLock::acquire(&storage).is_err());
    let engine = Engine::start(EngineConfig {
        storage_dir: storage.clone(),
        receive_dir: dir.path().join("received"),
        name: "IPC check".into(),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let e = engine.clone();
    let path = storage.clone();
    let thread = std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            tokio::select! {result=oneconnect_daemon::serve(e,&path)=>result.unwrap(),_=stopped=>{}}
        });
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let snapshot = loop {
        if let Ok(v) = Client::request(&storage, json!({"action":"snapshot"})) {
            break v;
        }
        assert!(Instant::now() < deadline, "IPC startup timed out");
        std::thread::sleep(Duration::from_millis(30));
    };
    assert_eq!(snapshot["ok"], true);
    assert_eq!(snapshot["snapshot"]["localDevice"]["name"], "IPC check");
    let renamed = Client::request(
        &storage,
        json!({"action":"rename_local","name":"Renamed device"}),
    )
    .unwrap();
    assert_eq!(renamed["snapshot"]["localDevice"]["name"], "Renamed device");
    let unsupported = Client::request(
        &storage,
        json!({"action":"execute_shell","command":"whoami"}),
    )
    .unwrap();
    assert_eq!(unsupported["ok"], false);
    assert_eq!(unsupported["error"], "Unknown service action");
    let invalid =
        Client::request(&storage, json!({"action":"connect","address":"invalid"})).unwrap();
    assert_eq!(invalid["ok"], false);
    let peer = Engine::start(EngineConfig {
        storage_dir: dir.path().join("peer-state"),
        receive_dir: dir.path().join("peer-received"),
        name: "IPC peer".into(),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap();
    peer.connect(&format!(
        "127.0.0.1:{}",
        engine.snapshot().local_device.port
    ))
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while peer.snapshot().pairing_requests.is_empty()
        || engine.snapshot().pairing_requests.is_empty()
    {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    peer.approve_pairing(&peer.snapshot().pairing_requests[0].id)
        .unwrap();
    engine
        .approve_pairing(&engine.snapshot().pairing_requests[0].id)
        .unwrap();
    while engine.snapshot().peers.iter().all(|p| !p.paired) {
        assert!(Instant::now() < deadline);
        std::thread::sleep(Duration::from_millis(10));
    }
    let peer_id = peer.snapshot().local_device.id;
    let blocked = Client::request(
        &storage,
        json!({"action":"set_permission","peerId":peer_id,"permission":"text","value":"block"}),
    )
    .unwrap();
    assert_eq!(blocked["ok"], true);
    assert_eq!(
        blocked["snapshot"]["peers"][0]["permissions"]["receiveText"],
        false
    );
    assert_eq!(
        blocked["snapshot"]["peers"][0]["permissions"]["receiveFiles"],
        true
    );
    let bad_permission = Client::request(
        &storage,
        json!({"action":"set_permission","peerId":peer_id,"permission":"shell","value":"allow"}),
    )
    .unwrap();
    assert_eq!(bad_permission["ok"], false);
    peer.stop();
    stop.send(()).unwrap();
    thread.join().unwrap();
    engine.stop();
    drop(guard);
    assert!(DaemonLock::acquire(&storage).is_ok());
}
