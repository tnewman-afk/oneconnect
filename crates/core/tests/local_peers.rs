// SPDX-License-Identifier: GPL-3.0-only
use oneconnect_core::{Engine, EngineConfig};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

fn peer(dir: &std::path::Path, name: &str) -> Arc<Engine> {
    Engine::start(EngineConfig {
        storage_dir: dir.join(name).join("state"),
        receive_dir: dir.join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap()
}
fn until(mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(8);
    while !check() {
        assert!(
            Instant::now() < deadline,
            "Timed out waiting for peer state"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
fn connect(a: &Arc<Engine>, b: &Arc<Engine>) {
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    until(|| a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1);
}
fn pair(a: &Arc<Engine>, b: &Arc<Engine>) {
    connect(a, b);
    let ar = a.snapshot().pairing_requests[0].clone();
    let br = b.snapshot().pairing_requests[0].clone();
    assert_eq!(ar.verification_code, br.verification_code);
    a.approve_pairing(&ar.id).unwrap();
    assert!(a.send_text(&br.peer_id, "secret", "text").is_err());
    b.approve_pairing(&br.id).unwrap();
    until(|| {
        a.snapshot().peers.iter().any(|p| p.paired) && b.snapshot().peers.iter().any(|p| p.paired)
    });
}

#[test]
fn verified_pairing_streamed_file_text_and_revocation() {
    let dir = tempfile::tempdir().unwrap();
    let a = peer(dir.path(), "Laptop");
    let b = peer(dir.path(), "Phone");
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    connect(&a, &b);
    assert!(a.send_text(&bid, "before approval", "clipboard").is_err());
    let ar = a.snapshot().pairing_requests[0].clone();
    let br = b.snapshot().pairing_requests[0].clone();
    assert_eq!(ar.verification_code, br.verification_code);
    assert_eq!(ar.id, br.id);
    a.approve_pairing(&ar.id).unwrap();
    assert!(a.send_text(&bid, "one approval", "text").is_err());
    b.approve_pairing(&br.id).unwrap();
    until(|| a.snapshot().peers.iter().any(|p| p.paired));
    a.send_text(&bid, "Hello from the real Rust engine", "clipboard")
        .unwrap();
    until(|| !b.snapshot().received_messages().is_empty());
    assert_eq!(b.snapshot().received_messages()[0].peer_id, aid);
    assert_eq!(
        b.snapshot().received_messages()[0].text,
        "Hello from the real Rust engine"
    );
    let data: Vec<u8> = (0..2_100_123).map(|i| (i % 251) as u8).collect();
    let source = dir.path().join("Holiday photo.jpg");
    std::fs::write(&source, &data).unwrap();
    let id = a.send_file(&bid, &source).unwrap();
    until(|| {
        a.snapshot()
            .transfers
            .iter()
            .any(|t| t.id == id && t.status == "complete")
    });
    assert_eq!(
        std::fs::read(dir.path().join("Phone/received/Holiday photo.jpg")).unwrap(),
        data
    );
    let second = a.send_file(&bid, &source).unwrap();
    until(|| {
        a.snapshot()
            .transfers
            .iter()
            .any(|t| t.id == second && t.status == "complete")
    });
    assert_eq!(
        std::fs::read(dir.path().join("Phone/received/Holiday photo (1).jpg")).unwrap(),
        data
    );
    assert!(a.send_text(&bid, &"x".repeat(32769), "text").is_err());
    assert!(a.send_text(&bid, "x", "shell").is_err());
    a.unpair(&bid).unwrap();
    assert!(a.send_text(&bid, "after revocation", "text").is_err());
    until(|| b.snapshot().peers.iter().all(|p| !p.online));
    assert!(a.approve_pairing(&ar.id).is_err());
    a.stop();
    b.stop();
}

#[test]
fn pair_rejection_and_persistent_identity() {
    let dir = tempfile::tempdir().unwrap();
    let a = peer(dir.path(), "A");
    let b = peer(dir.path(), "B");
    let original = a.snapshot().local_device.id;
    connect(&a, &b);
    let old = a.snapshot().pairing_requests[0].clone();
    a.reject_pairing(&old.id).unwrap();
    until(|| b.snapshot().pairing_requests.is_empty());
    assert!(a.approve_pairing(&old.id).is_err());
    a.stop();
    b.stop();
    drop(a);
    drop(b);
    std::thread::sleep(Duration::from_millis(80));
    let restarted = peer(dir.path(), "A");
    assert_eq!(restarted.snapshot().local_device.id, original);
    restarted.stop();
}

#[test]
fn persisted_trust_reconnects_without_a_new_pairing_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let a = peer(dir.path(), "A");
    let b = peer(dir.path(), "B");
    pair(&a, &b);
    let bid = b.snapshot().local_device.id;
    a.stop();
    b.stop();
    drop(a);
    drop(b);
    std::thread::sleep(Duration::from_millis(100));
    let a = peer(dir.path(), "A");
    let b = peer(dir.path(), "B");
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    until(|| {
        a.snapshot().peers.iter().any(|p| p.online && p.paired)
            && b.snapshot().peers.iter().any(|p| p.online && p.paired)
    });
    assert!(a.snapshot().pairing_requests.is_empty());
    a.send_text(&bid, "trust survives restart", "text").unwrap();
    until(|| !b.snapshot().received_messages().is_empty());
    a.stop();
    b.stop();
}

#[test]
fn unsafe_filenames_and_addresses_are_rejected() {
    for name in [
        "../secret",
        "..",
        "C:\\secret",
        "photo.jpg ",
        "NUL.png",
        "test\n.txt",
        "a/b",
        "CON",
    ] {
        assert!(
            oneconnect_core::validate_file_name(name).is_err(),
            "accepted {name:?}"
        );
    }
    assert!(oneconnect_core::validate_file_name("Summer 🌅.jpg").is_ok());
    let dir = tempfile::tempdir().unwrap();
    let a = peer(dir.path(), "A");
    assert!(a.connect("not-an-address").is_err());
    a.stop();
}

#[test]
fn paired_peers_reconnect_automatically_after_restart() {
    let dir = tempfile::tempdir().unwrap();
    let a = peer(dir.path(), "A");
    let b = peer(dir.path(), "B");
    pair(&a, &b);
    let ap = a.snapshot().local_device.port;
    let bp = b.snapshot().local_device.port;
    a.stop();
    b.stop();
    drop(a);
    drop(b);
    std::thread::sleep(Duration::from_millis(100));
    let a = Engine::start(EngineConfig {
        storage_dir: dir.path().join("A/state"),
        receive_dir: dir.path().join("A/received"),
        name: "A".into(),
        bind_address: "127.0.0.1".into(),
        port: ap,
        ..Default::default()
    })
    .unwrap();
    let b = Engine::start(EngineConfig {
        storage_dir: dir.path().join("B/state"),
        receive_dir: dir.path().join("B/received"),
        name: "B".into(),
        bind_address: "127.0.0.1".into(),
        port: bp,
        ..Default::default()
    })
    .unwrap();
    until(|| {
        a.snapshot().peers.iter().any(|p| p.online && p.paired)
            && b.snapshot().peers.iter().any(|p| p.online && p.paired)
    });
    assert!(a.snapshot().pairing_requests.is_empty());
    assert!(b.snapshot().pairing_requests.is_empty());
    a.stop();
    b.stop();
}

#[test]
fn unpair_closes_live_sessions_even_if_persisting_revocation_fails() {
    let dir = tempfile::tempdir().unwrap();
    let a = peer(dir.path(), "A");
    let b = peer(dir.path(), "B");
    pair(&a, &b);
    let bid = b.snapshot().local_device.id;
    let trust = dir.path().join("A/state/trusted.json");
    std::fs::remove_file(&trust).unwrap();
    std::fs::create_dir(&trust).unwrap();
    assert!(a.unpair(&bid).is_err());
    assert!(a.send_text(&bid, "revoked", "text").is_err());
    until(|| b.snapshot().peers.iter().all(|p| !p.online));
    assert!(a.snapshot().peers.iter().all(|p| !p.online && !p.paired));
    a.stop();
    b.stop();
}
