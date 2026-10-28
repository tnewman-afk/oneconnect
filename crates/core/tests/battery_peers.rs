// SPDX-License-Identifier: GPL-3.0-only
use oneconnect_core::{BatteryStatus, Engine, EngineConfig};
use std::{
    path::Path,
    sync::Arc,
    time::{Duration, Instant},
};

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
fn wait(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(12);
    while !predicate() {
        assert!(
            Instant::now() < deadline,
            "Timed out waiting for battery peer state"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn pair(a: &Arc<Engine>, b: &Arc<Engine>) {
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    wait(|| !a.snapshot().pairing_requests.is_empty() && !b.snapshot().pairing_requests.is_empty());
    let ar = a.snapshot().pairing_requests[0].clone();
    let br = b.snapshot().pairing_requests[0].clone();
    assert_eq!(ar.verification_code, br.verification_code);
    a.approve_pairing(&ar.id).unwrap();
    b.approve_pairing(&br.id).unwrap();
    wait(|| {
        a.snapshot().peers.iter().any(|p| p.paired && p.online)
            && b.snapshot().peers.iter().any(|p| p.paired && p.online)
    });
}

#[test]
fn battery_opt_in_round_trip_withdrawal_and_reconnect_are_private_by_default() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    a.update_local_battery(Some(BatteryStatus {
        level: 73,
        charging: true,
    }))
    .unwrap();
    b.update_local_battery(Some(BatteryStatus {
        level: 42,
        charging: false,
    }))
    .unwrap();
    pair(&a, &b);
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    // Protected text proves the reader ran after pairing. Default battery grants
    // remain off in both directions despite valid provider values.
    a.send_text(&bid, "reader barrier", "text").unwrap();
    wait(|| !b.snapshot().received_messages().is_empty());
    assert!(b.snapshot().peers[0].battery.is_none());
    assert!(a.snapshot().peers[0].battery.is_none());

    a.set_permission(&bid, "battery", "allow").unwrap();
    wait(|| b.snapshot().peers[0].battery.is_some());
    assert_eq!(b.snapshot().peers[0].battery.unwrap().level, 73);
    assert!(b.snapshot().peers[0].battery.unwrap().charging);
    assert!(
        a.snapshot().peers[0].battery.is_none(),
        "A's grant cannot disclose B's reading"
    );
    a.set_permission(&bid, "battery", "block").unwrap();
    wait(|| b.snapshot().peers[0].battery.is_none());
    a.update_local_battery(Some(BatteryStatus {
        level: 99,
        charging: false,
    }))
    .unwrap();
    a.send_text(&bid, "after revocation", "text").unwrap();
    wait(|| b.snapshot().received_messages().len() == 2);
    assert!(b.snapshot().peers[0].battery.is_none());

    b.set_permission(&aid, "battery", "allow").unwrap();
    wait(|| a.snapshot().peers[0].battery.is_some());
    b.update_local_battery(None).unwrap();
    wait(|| a.snapshot().peers[0].battery.is_none());
    a.stop();
    b.stop();
    drop(a);
    drop(b);
    std::thread::sleep(Duration::from_millis(60));
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    assert!(a.snapshot().local_battery.is_none());
    assert!(b.snapshot().local_battery.is_none());
    assert!(a.snapshot().peers[0].battery.is_none());
    assert!(b.snapshot().peers[0].battery.is_none());
    assert!(!a.snapshot().peers[0].permissions.share_battery);
    assert!(b.snapshot().peers[0].permissions.share_battery);
    // Saved outgoing opt-in applies on reconnect after a fresh provider reading.
    b.update_local_battery(Some(BatteryStatus {
        level: 41,
        charging: false,
    }))
    .unwrap();
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    wait(|| a.snapshot().peers[0].battery.is_some());
    assert_eq!(a.snapshot().peers[0].battery.unwrap().level, 41);
    assert!(b.snapshot().peers[0].battery.is_none());
    b.unpair(&aid).unwrap();
    wait(|| !a.snapshot().peers[0].online && !b.snapshot().peers[0].online);
    assert!(a.snapshot().peers[0].battery.is_none());
    assert!(!b.snapshot().peers[0].permissions.share_battery);
    pair(&a, &b);
    b.send_text(&aid, "fresh pairing barrier", "text").unwrap();
    wait(|| !a.snapshot().received_messages().is_empty());
    assert!(!a.snapshot().peers[0].permissions.share_battery);
    assert!(!b.snapshot().peers[0].permissions.share_battery);
    assert!(a.snapshot().peers[0].battery.is_none());
    assert!(b.snapshot().peers[0].battery.is_none());
    a.stop();
    b.stop();
}
