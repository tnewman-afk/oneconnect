// SPDX-License-Identifier: GPL-3.0-only
//! Profile propagation, persistence, discovery labels and the stable port.
use super::*;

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
    let deadline = Instant::now() + Duration::from_secs(8);
    while !predicate() {
        assert!(Instant::now() < deadline, "Profile state did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn address(engine: &Engine) -> String {
    format!("127.0.0.1:{}", engine.snapshot().local_device.port)
}
fn pair(a: &Arc<Engine>, b: &Arc<Engine>) {
    a.connect(&address(b)).unwrap();
    until(|| a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1);
    let ar = a.snapshot().pairing_requests[0].clone();
    let br = b.snapshot().pairing_requests[0].clone();
    a.approve_pairing(&ar.id).unwrap();
    b.approve_pairing(&br.id).unwrap();
    until(|| {
        a.snapshot().peers.iter().any(|p| p.paired && p.online)
            && b.snapshot().peers.iter().any(|p| p.paired && p.online)
    });
}
fn peer_name(engine: &Engine, id: &str) -> Option<String> {
    engine
        .snapshot()
        .peers
        .into_iter()
        .find(|p| p.id == id)
        .map(|p| p.name)
}
fn trusted_name(root: &Path, owner: &str, id: &str) -> Option<String> {
    let trusted: BTreeMap<String, Peer> =
        serde_json::from_slice(&std::fs::read(root.join(owner).join("state/trusted.json")).ok()?)
            .ok()?;
    trusted.get(id).map(|p| p.name.clone())
}

#[test]
fn rename_reaches_a_connected_peer_at_once_and_survives_its_restart() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "Laptop");
    let b = engine(root.path(), "Phone");
    let aid = a.snapshot().local_device.id;
    pair(&a, &b);
    let started = Instant::now();
    a.rename_local("  Thomas’s ThinkPad ").unwrap();
    until(|| peer_name(&b, &aid).as_deref() == Some("Thomas’s ThinkPad"));
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_millis(300),
        "rename took {elapsed:?}"
    );
    assert_eq!(a.snapshot().local_device.name, "Thomas’s ThinkPad");
    // Debounced persistence on the receiving device, without a reconnect.
    until(|| trusted_name(root.path(), "Phone", &aid).as_deref() == Some("Thomas’s ThinkPad"));
    a.stop();
    b.stop();
    drop(b);
    std::thread::sleep(Duration::from_millis(80));
    let b = engine(root.path(), "Phone");
    assert_eq!(peer_name(&b, &aid).as_deref(), Some("Thomas’s ThinkPad"));
    b.stop();
}

#[test]
fn unchanged_or_invalid_names_send_nothing_and_change_nothing() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let before = lock(&a.state).profile_revision;
    a.rename_local("A").unwrap();
    assert_eq!(lock(&a.state).profile_revision, before);
    for invalid in ["", "   ", "line\nbreak", &"x".repeat(65)] {
        assert!(a.rename_local(invalid).is_err(), "accepted {invalid:?}");
    }
    assert_eq!(a.snapshot().local_device.name, "A");
    // 64 characters is the limit whatever their encoded size.
    a.rename_local(&"é".repeat(64)).unwrap();
    assert!(a.rename_local(&"é".repeat(65)).is_err());
    assert_eq!(validate_device_name(" Pixel 9 ").unwrap(), "Pixel 9");
    a.stop();
}

#[test]
fn a_rename_before_approval_relabels_only_the_pairing_request() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let aid = a.snapshot().local_device.id;
    a.connect(&address(&b)).unwrap();
    until(|| b.snapshot().pairing_requests.len() == 1);
    a.rename_local("Work laptop").unwrap();
    until(|| b.snapshot().pairing_requests[0].peer_name == "Work laptop");
    assert_eq!(peer_name(&b, &aid).as_deref(), Some("Work laptop"));
    assert!(trusted_name(root.path(), "B", &aid).is_none());
    a.stop();
    b.stop();
}

#[test]
fn stale_profiles_are_ignored() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let aid = a.snapshot().local_device.id;
    pair(&a, &b);
    a.rename_local("Newest").unwrap();
    until(|| peer_name(&b, &aid).as_deref() == Some("Newest"));
    let session = lock(&a.state).sessions.values().next().unwrap().clone();
    session
        .tx
        .try_send(Frame::Control(Control::Profile {
            name: "Older".into(),
            device_type: "laptop".into(),
            revision: 1,
        }))
        .unwrap();
    a.send_text(&b.snapshot().local_device.id, "after", "text")
        .unwrap();
    until(|| !b.snapshot().received_messages().is_empty());
    assert_eq!(peer_name(&b, &aid).as_deref(), Some("Newest"));
    a.stop();
    b.stop();
}

#[test]
fn discovery_labels_nearby_devices_but_never_renames_a_paired_one() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let bid = b.snapshot().local_device.id;
    pair(&a, &b);
    let announce = |id: &str, name: &str| {
        let properties = [
            ("id", id),
            ("name", name),
            ("platform", "android"),
            ("type", "phone"),
        ];
        let info = mdns_sd::ServiceInfo::new(
            SERVICE_TYPE,
            &format!("OneConnect-{}", &id[..12]),
            "host.local.",
            "127.0.0.1",
            45454,
            &properties[..],
        )
        .unwrap()
        .as_resolved_service();
        a.discovered(&info);
    };
    announce(&bid, "Spoofed name");
    assert_eq!(peer_name(&a, &bid).as_deref(), Some("B"));
    let nearby = "ab".repeat(32);
    announce(&nearby, "Mum’s phone");
    assert_eq!(peer_name(&a, &nearby).as_deref(), Some("Mum’s phone"));
    announce(&nearby, "Mum’s Pixel");
    let found = a
        .snapshot()
        .peers
        .into_iter()
        .find(|p| p.id == nearby)
        .unwrap();
    assert_eq!(found.name, "Mum’s Pixel");
    assert_eq!(found.device_type, "phone");
    a.undiscovered(&format!("OneConnect-{}.{SERVICE_TYPE}", &nearby[..12]));
    assert!(peer_name(&a, &nearby).is_none());
    a.undiscovered(&format!("OneConnect-{}.{SERVICE_TYPE}", &bid[..12]));
    assert!(peer_name(&a, &bid).is_some());
    a.stop();
    b.stop();
}

#[test]
fn the_stable_port_falls_back_inside_its_range_and_is_reused() {
    let root = tempfile::tempdir().unwrap();
    // A free block of three ports below the ephemeral range, which parallel
    // tests consume sequentially. Hold the first port.
    let seed = u16::from_le_bytes(uuid::Uuid::new_v4().as_bytes()[..2].try_into().unwrap());
    let (blocker, base) = (0..200)
        .map(|attempt| 20_000 + (seed.wrapping_add(attempt * 37) % 9_000))
        .find_map(|base| {
            let blocker = std::net::TcpListener::bind(("127.0.0.1", base)).ok()?;
            let free = (1..3)
                .all(|offset| std::net::TcpListener::bind(("127.0.0.1", base + offset)).is_ok());
            free.then_some((blocker, base))
        })
        .expect("a free port block");
    let config = |name: &str| EngineConfig {
        storage_dir: root.path().join(name).join("state"),
        receive_dir: root.path().join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        port: base,
        port_attempts: 3,
        ..Default::default()
    };
    let first = Engine::start(config("A")).unwrap();
    let chosen = first.snapshot().local_device.port;
    assert!((base + 1..base + 3).contains(&chosen), "bound {chosen}");
    first.stop();
    drop(first);
    drop(blocker);
    std::thread::sleep(Duration::from_millis(80));
    // The saved port wins over the now-free preferred one.
    let again = Engine::start(config("A")).unwrap();
    assert_eq!(again.snapshot().local_device.port, chosen);
    again.stop();
}

#[test]
fn last_seen_and_reported_type_are_kept_for_offline_display() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = Engine::start(EngineConfig {
        storage_dir: root.path().join("B/state"),
        receive_dir: root.path().join("B/received"),
        name: "B".into(),
        device_type: "phone".into(),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap();
    let bid = b.snapshot().local_device.id;
    pair(&a, &b);
    let seen = a
        .snapshot()
        .peers
        .iter()
        .find(|p| p.id == bid)
        .unwrap()
        .last_seen;
    b.stop();
    until(|| a.snapshot().peers.iter().all(|p| !p.online));
    a.stop();
    drop(a);
    std::thread::sleep(Duration::from_millis(80));
    let a = engine(root.path(), "A");
    let saved = a
        .snapshot()
        .peers
        .into_iter()
        .find(|p| p.id == bid)
        .unwrap();
    assert!(saved.last_seen >= seen && saved.last_seen > 0);
    assert_eq!(saved.device_type, "phone");
    assert!(!saved.online);
    a.stop();
}
