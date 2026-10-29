// SPDX-License-Identifier: GPL-3.0-only
//! Device groups between real engines on loopback.
use super::*;

fn config(root: &Path, name: &str, port: u16) -> EngineConfig {
    EngineConfig {
        storage_dir: root.join(name).join("state"),
        receive_dir: root.join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        port,
        extra_features: vec!["files.folders".into()],
        ..Default::default()
    }
}
fn until(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !predicate() {
        assert!(Instant::now() < deadline, "State did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn pair(a: &Arc<Engine>, b: &Arc<Engine>) -> String {
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    until(|| a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1);
    for e in [a, b] {
        let request = e.snapshot().pairing_requests[0].id.clone();
        e.approve_pairing(&request).unwrap();
    }
    let (aid, bid) = (a.snapshot().local_device.id, b.snapshot().local_device.id);
    until(|| {
        a.snapshot()
            .peers
            .iter()
            .any(|p| p.id == bid && p.paired && p.online)
            && b.snapshot()
                .peers
                .iter()
                .any(|p| p.id == aid && p.paired && p.online)
    });
    bid
}
fn ports(count: u16) -> u16 {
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
fn groups_hold_only_paired_devices_keep_their_rules_and_survive_a_restart() {
    let root = tempfile::tempdir().unwrap();
    let port = ports(2);
    let a = Engine::start(config(root.path(), "A", port)).unwrap();
    let b = Engine::start(config(root.path(), "B", port + 1)).unwrap();
    let bid = pair(&a, &b);
    let stranger = "f".repeat(64);
    assert!(a.create_group("Laptops", &[stranger]).is_err());
    assert!(a.create_group("", &[]).is_err());
    assert!(a.create_group(&"x".repeat(65), &[]).is_err());
    let id = a
        .create_group("  Computers ", &[bid.clone(), bid.clone()])
        .unwrap();
    assert!(a.create_group("computers", &[]).is_err());
    let group = a.snapshot().groups[0].clone();
    assert_eq!(
        (group.name.as_str(), group.members.clone()),
        ("Computers", vec![bid.clone()])
    );
    a.rename_group(&id, "My computers").unwrap();
    a.add_to_my_devices(&bid).unwrap();
    a.add_to_my_devices(&bid).unwrap();
    let mine = a
        .snapshot()
        .groups
        .into_iter()
        .find(|g| g.name == MY_DEVICES)
        .unwrap();
    assert_eq!(mine.members, vec![bid.clone()]);
    // Sealed on disk, restored on start.
    let stored = std::fs::read(root.path().join("A/state/groups.bin")).unwrap();
    assert!(!stored.windows(12).any(|w| w == b"My computers"));
    a.stop();
    let a = Engine::start(config(root.path(), "A", port)).unwrap();
    let names: Vec<String> = a.snapshot().groups.into_iter().map(|g| g.name).collect();
    assert_eq!(names, ["My computers", MY_DEVICES]);
    a.delete_group(&id).unwrap();
    assert!(a.delete_group(&id).is_err());
    // Forgetting a device takes it out of every group.
    a.unpair(&bid).unwrap();
    assert!(a.snapshot().groups.iter().all(|g| g.members.is_empty()));
    a.stop();
    b.stop();
}

#[test]
fn a_group_send_reaches_connected_members_now_and_others_when_they_connect() {
    let root = tempfile::tempdir().unwrap();
    let port = ports(3);
    let a = Engine::start(config(root.path(), "A", port)).unwrap();
    let b = Engine::start(config(root.path(), "B", port + 1)).unwrap();
    let c = Engine::start(config(root.path(), "C", port + 2)).unwrap();
    let aid = a.snapshot().local_device.id;
    let bid = pair(&a, &b);
    let cid = pair(&a, &c);
    for e in [&b, &c] {
        e.set_permission(&aid, "files", "allow").unwrap();
    }
    let group = a.create_group("Home", &[bid.clone(), cid.clone()]).unwrap();
    c.stop();
    until(|| a.snapshot().peers.iter().any(|p| p.id == cid && !p.online));
    let source = root.path().join("plan.txt");
    std::fs::write(&source, b"weekend plan").unwrap();
    let texts = a.send_text_to_group(&group, "Dinner at 7", "text").unwrap();
    let files = a.send_to_group(&group, &source).unwrap();
    assert!(
        texts
            .iter()
            .chain(&files)
            .all(|s| s.id.is_some() && s.error.is_none()),
        "{texts:?} {files:?}"
    );
    let got = |e: &Engine| {
        e.snapshot()
            .received_messages()
            .iter()
            .any(|m| m.text == "Dinner at 7")
            && e.snapshot()
                .transfers
                .iter()
                .any(|t| t.file_name == "plan.txt" && t.status == "complete")
    };
    until(|| got(&b));
    // C is away: its copy waits, then arrives when it returns.
    let waiting = files
        .iter()
        .find(|s| s.peer_id == cid)
        .unwrap()
        .id
        .clone()
        .unwrap();
    assert_eq!(
        a.snapshot()
            .transfers
            .iter()
            .find(|t| t.id == waiting)
            .unwrap()
            .status,
        "queued"
    );
    let c = Engine::start(config(root.path(), "C", port + 2)).unwrap();
    until(|| got(&c));
    assert_eq!(
        std::fs::read(root.path().join("C/received/plan.txt")).unwrap(),
        b"weekend plan"
    );
    assert!(a.send_text_to_group(&group, "x", "clipboardSync").is_err());
    let empty = a.create_group("Nobody", &[]).unwrap();
    assert!(a.send_text_to_group(&empty, "x", "text").is_err());
    a.stop();
    b.stop();
    c.stop();
}

#[test]
fn a_folder_for_an_offline_member_waits_and_arrives_when_it_returns() {
    let root = tempfile::tempdir().unwrap();
    let port = ports(2);
    let a = Engine::start(config(root.path(), "A", port)).unwrap();
    let b = Engine::start(config(root.path(), "B", port + 1)).unwrap();
    let aid = a.snapshot().local_device.id;
    let bid = pair(&a, &b);
    b.set_permission(&aid, "files", "allow").unwrap();
    let group = a
        .create_group("Studio", std::slice::from_ref(&bid))
        .unwrap();
    b.stop();
    until(|| a.snapshot().peers.iter().any(|p| p.id == bid && !p.online));
    let folder = root.path().join("Sketches");
    std::fs::create_dir_all(folder.join("week 1")).unwrap();
    std::fs::write(folder.join("week 1/cat.txt"), b"a cat").unwrap();
    let sends = a.send_to_group(&group, &folder).unwrap();
    assert!(
        sends[0].id.is_some() && sends[0].error.is_none(),
        "{sends:?}"
    );
    let b = Engine::start(config(root.path(), "B", port + 1)).unwrap();
    until(|| {
        root.path()
            .join("B/received/Sketches/week 1/cat.txt")
            .exists()
    });
    until(|| {
        std::fs::read(root.path().join("B/received/Sketches/week 1/cat.txt"))
            .ok()
            .as_deref()
            == Some(&b"a cat"[..])
    });
    a.stop();
    b.stop();
}
