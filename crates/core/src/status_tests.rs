// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn engine(root: &Path, name: &str) -> Arc<Engine> {
    Engine::start(EngineConfig {
        storage_dir: root.join(name).join("state"),
        receive_dir: root.join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        port: 0,
        ..Default::default()
    })
    .unwrap()
}
fn until(mut predicate: impl FnMut() -> bool) {
    let started = Instant::now();
    while !predicate() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "State did not settle"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn pair(a: &Arc<Engine>, b: &Arc<Engine>) -> (String, String) {
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    until(|| a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1);
    a.approve_pairing(&a.snapshot().pairing_requests[0].id)
        .unwrap();
    b.approve_pairing(&b.snapshot().pairing_requests[0].id)
        .unwrap();
    until(|| {
        [a, b].iter().all(|e| {
            e.snapshot()
                .peers
                .iter()
                .any(|p| p.paired && p.online && p.capabilities.is_some())
        })
    });
    (a.snapshot().local_device.id, b.snapshot().local_device.id)
}
fn status() -> PhoneStatus {
    PhoneStatus {
        signal: Some(3),
        network: Some("wifi".into()),
        storage_free: Some(10),
        storage_total: Some(64),
        ringer: Some("vibrate".into()),
    }
}

#[test]
fn a_phone_shares_its_status_only_while_it_allows_it() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone");
    let pc = engine(root.path(), "PC");
    let (phone_id, pc_id) = pair(&phone, &pc);
    phone.update_local_status(Some(status())).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(pc.snapshot().statuses.is_empty());
    // Allowing it sends the current reading at once.
    phone.set_permission(&pc_id, "status", "allow").unwrap();
    until(|| {
        pc.snapshot()
            .statuses
            .iter()
            .any(|s| s.peer_id == phone_id && s.status == status())
    });
    // Changes follow.
    let silent = PhoneStatus {
        ringer: Some("silent".into()),
        ..status()
    };
    phone.update_local_status(Some(silent.clone())).unwrap();
    until(|| pc.snapshot().statuses.iter().any(|s| s.status == silent));
    // Turning it off clears it on the PC.
    phone.set_permission(&pc_id, "status", "block").unwrap();
    until(|| pc.snapshot().statuses.is_empty());
    phone.update_local_status(Some(status())).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(pc.snapshot().statuses.is_empty());
    phone.stop();
    pc.stop();
}

#[test]
fn status_is_sent_on_reconnect_and_cleared_when_the_phone_leaves() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone");
    let pc = engine(root.path(), "PC");
    let (phone_id, pc_id) = pair(&phone, &pc);
    phone.set_permission(&pc_id, "status", "allow").unwrap();
    phone.update_local_status(Some(status())).unwrap();
    until(|| !pc.snapshot().statuses.is_empty());
    phone.stop();
    until(|| pc.snapshot().statuses.is_empty());
    // A reading taken before connecting arrives as soon as it connects.
    let phone = engine(root.path(), "Phone");
    phone.update_local_status(Some(status())).unwrap();
    phone
        .connect(&format!("127.0.0.1:{}", pc.snapshot().local_device.port))
        .unwrap();
    until(|| pc.snapshot().statuses.iter().any(|s| s.peer_id == phone_id));
    phone.stop();
    pc.stop();
}

#[test]
fn impossible_readings_are_refused() {
    for bad in [
        PhoneStatus {
            signal: Some(5),
            ..status()
        },
        PhoneStatus {
            network: Some("5g".into()),
            ..status()
        },
        PhoneStatus {
            ringer: Some("loud".into()),
            ..status()
        },
        PhoneStatus {
            storage_free: Some(65),
            ..status()
        },
    ] {
        assert!(validate(&bad).is_err());
    }
    assert!(validate(&PhoneStatus::default()).is_ok());
}
