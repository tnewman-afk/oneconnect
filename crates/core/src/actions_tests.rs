// SPDX-License-Identifier: GPL-3.0-only
use super::*;

fn engine(root: &Path, name: &str, features: &[&str]) -> Arc<Engine> {
    Engine::start(EngineConfig {
        storage_dir: root.join(name).join("state"),
        receive_dir: root.join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        port: 0,
        extra_features: features.iter().map(|f| (*f).to_owned()).collect(),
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
            e.snapshot().peers.iter().any(|p| {
                p.paired && p.online && p.capabilities.is_some() && p.grants_from_peer.is_some()
            })
        })
    });
    (a.snapshot().local_device.id, b.snapshot().local_device.id)
}
fn grants(engine: &Engine, of: &str) -> Vec<String> {
    engine
        .snapshot()
        .peers
        .into_iter()
        .find(|p| p.id == of)
        .and_then(|p| p.grants_from_peer)
        .unwrap_or_default()
}

#[test]
fn a_device_rings_only_while_it_allows_it_and_either_side_can_stop() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &["ring"]);
    let pc = engine(root.path(), "PC", &["ring", "lock", "awake"]);
    let (phone_id, pc_id) = pair(&phone, &pc);
    // Off until the ringing device allows it.
    assert!(phone.request_action(&pc_id, "ring", true).is_err());
    pc.set_permission(&phone_id, "ring", "allow").unwrap();
    until(|| grants(&phone, &pc_id).iter().any(|g| g == "ring"));
    phone.request_action(&pc_id, "ring", true).unwrap();
    until(|| {
        pc.snapshot()
            .actions
            .iter()
            .any(|a| a.incoming && a.kind == "ring" && a.peer_id == phone_id)
    });
    assert!(phone
        .snapshot()
        .actions
        .iter()
        .any(|a| !a.incoming && a.kind == "ring" && a.error.is_none()));
    assert!(pc.action_allowed(&phone_id, "ring"));
    // Stopped on the ringing device: the asking device sees it end.
    pc.stop_action(&phone_id, "ring");
    until(|| phone.snapshot().actions.is_empty() && pc.snapshot().actions.is_empty());
    // Turning the grant off ends a ring in progress.
    phone.request_action(&pc_id, "ring", true).unwrap();
    until(|| pc.snapshot().actions.iter().any(|a| a.kind == "ring"));
    pc.set_permission(&phone_id, "ring", "block").unwrap();
    until(|| phone.snapshot().actions.is_empty() && pc.snapshot().actions.is_empty());
    assert!(!pc.action_allowed(&phone_id, "ring"));
    phone.stop();
    pc.stop();
}

#[test]
fn lock_is_queued_once_for_the_platform_and_keep_awake_ends_when_the_device_leaves() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &["ring"]);
    let pc = engine(root.path(), "PC", &["ring", "lock", "awake"]);
    let (phone_id, pc_id) = pair(&phone, &pc);
    pc.set_permission(&phone_id, "lock", "allow").unwrap();
    pc.set_permission(&phone_id, "awake", "allow").unwrap();
    until(|| {
        let g = grants(&phone, &pc_id);
        g.iter().any(|f| f == "lock") && g.iter().any(|f| f == "awake")
    });
    assert!(phone.request_action(&pc_id, "lock", false).is_err());
    phone.request_action(&pc_id, "lock", true).unwrap();
    phone.request_action(&pc_id, "lock", true).unwrap();
    let mut locks = vec![];
    until(|| {
        locks.extend(pc.take_lock_requests());
        !locks.is_empty()
    });
    std::thread::sleep(Duration::from_millis(100));
    locks.extend(pc.take_lock_requests());
    assert!(!locks.is_empty() && locks.iter().all(|p| p == &phone_id));
    // Lock leaves nothing running on either side.
    assert!(phone.snapshot().actions.is_empty());

    phone.request_action(&pc_id, "awake", true).unwrap();
    until(|| {
        pc.snapshot()
            .actions
            .iter()
            .any(|a| a.incoming && a.kind == "awake")
    });
    phone.stop();
    until(|| pc.snapshot().actions.is_empty());
    pc.stop();
}

#[test]
fn a_phone_offers_its_lock_only_while_its_helper_runs() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &["ring"]);
    let pc = engine(root.path(), "PC", &["ring"]);
    let (phone_id, pc_id) = pair(&phone, &pc);
    let offers = |feature: &str| {
        pc.snapshot().peers.iter().any(|p| {
            p.id == phone_id
                && p.capabilities
                    .as_ref()
                    .is_some_and(|c| c.contains_key(feature))
        })
    };
    until(|| offers("ring"));
    phone.set_permission(&pc_id, "lock", "allow").unwrap();
    until(|| grants(&pc, &phone_id).iter().any(|g| g == "lock"));
    assert!(!offers("lock") && pc.request_action(&phone_id, "lock", true).is_err());

    phone.set_optional_features(vec!["lock".into()]);
    until(|| offers("lock"));
    let before = phone.revision();
    pc.request_action(&phone_id, "lock", true).unwrap();
    // A waiting platform wakes for the request instead of polling for it.
    assert!(phone.wait_for_change(before, Duration::from_secs(5)) > before);
    let mut locks = vec![];
    until(|| {
        locks.extend(phone.take_lock_requests());
        !locks.is_empty()
    });
    assert_eq!(locks, [pc_id]);

    phone.set_optional_features(vec![]);
    until(|| !offers("lock") && offers("ring"));
    phone.stop();
    pc.stop();
}

#[test]
fn older_builds_are_never_sent_actions_or_asked_for_them() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &["ring"]);
    let old = engine(root.path(), "Old", &[]);
    let (_, old_id) = pair(&phone, &old);
    let error = phone.request_action(&old_id, "ring", true).unwrap_err();
    assert!(error.to_string().contains("Update OneConnect"));
    assert!(phone.request_grant(&old_id, "ring").is_err());
    // The session survives: ordinary sharing still works.
    phone.send_text(&old_id, "still connected", "text").unwrap();
    until(|| !old.snapshot().received_messages().is_empty());
    phone.stop();
    old.stop();
}

#[test]
fn trust_saved_before_actions_existed_keeps_them_off() {
    let legacy: PeerPermissions =
        serde_json::from_str(r#"{"receiveFiles":true,"receiveText":true,"shareBattery":true}"#)
            .unwrap();
    assert!(!legacy.ring_device && !legacy.lock_device && !legacy.keep_awake);
    assert!(granted(&legacy)
        .iter()
        .all(|g| !ACTIONS.contains(&g.as_str())));
}

#[test]
fn forgetting_or_pairing_again_clears_actions_and_proximity_but_keeps_basics() {
    let mut permissions = PeerPermissions {
        receive_files: false,
        ring_device: true,
        lock_device: true,
        keep_awake: true,
        lock_when_away: true,
        share_media: true,
        ..PeerPermissions::default()
    };
    permissions.reset_consent();
    assert_eq!(
        permissions,
        PeerPermissions {
            receive_files: false,
            ..PeerPermissions::default()
        }
    );
}

#[test]
fn proximity_lock_is_a_local_setting_never_sent_as_a_grant() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &["ring"]);
    let pc = engine(root.path(), "PC", &["ring", "lock", "awake"]);
    let (phone_id, pc_id) = pair(&phone, &pc);
    pc.set_permission(&phone_id, "proximity", "allow").unwrap();
    assert!(pc
        .snapshot()
        .peers
        .iter()
        .any(|p| p.id == phone_id && p.permissions.lock_when_away));
    pc.set_permission(&phone_id, "ring", "allow").unwrap();
    until(|| grants(&phone, &pc_id).iter().any(|g| g == "ring"));
    assert!(!grants(&phone, &pc_id).iter().any(|g| g == "proximity"));
    assert!(phone.request_grant(&pc_id, "proximity").is_err());
    // The low-battery automation is local in the same way.
    pc.set_permission(&phone_id, "batteryAlert", "allow")
        .unwrap();
    assert!(pc
        .snapshot()
        .peers
        .iter()
        .any(|p| p.id == phone_id && p.permissions.alert_low_battery));
    assert!(!grants(&phone, &pc_id).iter().any(|g| g == "batteryAlert"));
    assert!(phone.request_grant(&pc_id, "batteryAlert").is_err());
    phone.stop();
    pc.stop();
}

#[test]
fn only_web_links_can_open_by_themselves() {
    for url in ["https://example.com/a?b=c", "http://192.168.1.2:8080/"] {
        assert!(openable(url), "{url}");
    }
    for url in [
        "file:///etc/passwd",
        "javascript:alert(1)",
        "https://",
        "https:///x",
        "https://a b",
        "ms-settings:",
        "https://x\u{7}y",
    ] {
        assert!(!openable(url), "{url}");
    }
}

#[test]
fn a_link_opens_on_a_device_that_allows_it_and_stays_in_activity() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &["ring"]);
    let pc = engine(root.path(), "PC", &["ring", "lock", "awake", "open"]);
    let (phone_id, pc_id) = pair(&phone, &pc);
    assert!(phone
        .open_on_device(&pc_id, "https://example.com/recipe")
        .is_err());
    pc.set_permission(&phone_id, "open", "allow").unwrap();
    until(|| grants(&phone, &pc_id).iter().any(|g| g == "open"));
    assert!(phone.open_on_device(&pc_id, "file:///C:/Windows").is_err());
    phone
        .open_on_device(&pc_id, " https://example.com/recipe ")
        .unwrap();
    let mut opened = vec![];
    until(|| {
        opened.extend(pc.take_open_requests());
        !opened.is_empty()
    });
    assert_eq!(
        opened,
        [(phone_id.clone(), "https://example.com/recipe".to_owned())]
    );
    assert!(pc
        .snapshot()
        .received_messages()
        .iter()
        .any(|m| m.kind == "link" && m.text.contains("example.com/recipe")));
    // A phone, which can't open links by itself, is never asked to.
    assert!(pc.open_on_device(&phone_id, "https://example.com").is_err());
    phone.stop();
    pc.stop();
}
