// SPDX-License-Identifier: GPL-3.0-only
use oneconnect_core::{Engine, EngineConfig, PeerPermissions};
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
            "Timed out waiting for peer state"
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
        a.snapshot().peers.iter().any(|p| p.paired) && b.snapshot().peers.iter().any(|p| p.paired)
    });
}
fn transfer_status(engine: &Engine, id: &str) -> String {
    engine
        .snapshot()
        .transfers
        .iter()
        .find(|t| t.id == id)
        .map(|t| t.status.clone())
        .unwrap_or_default()
}
fn complete_file(a: &Arc<Engine>, b: &Arc<Engine>, path: &Path) -> String {
    let id = a.send_file(&b.snapshot().local_device.id, path).unwrap();
    wait(|| ["complete", "failed", "cancelled"].contains(&transfer_status(a, &id).as_str()));
    assert_eq!(
        transfer_status(a, &id),
        "complete",
        "{:?}",
        a.snapshot().transfers
    );
    id
}
fn permissions(engine: &Engine, id: &str) -> PeerPermissions {
    engine
        .snapshot()
        .peers
        .iter()
        .find(|p| p.id == id)
        .unwrap()
        .permissions
        .clone()
}

#[test]
fn deny_and_reenable_incoming_sharing_without_blocking_outgoing() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    b.set_permission(&aid, "text", "block").unwrap();
    for kind in ["text", "link", "clipboard"] {
        a.send_text(&bid, &format!("blocked {kind}"), kind).unwrap();
    }
    let file = root.path().join("Check.txt");
    std::fs::write(&file, b"checked file bytes").unwrap();
    complete_file(&a, &b, &file);
    assert!(b.snapshot().received_messages().is_empty());
    b.set_permission(&aid, "files", "block").unwrap();
    let denied = a.send_file(&bid, &file).unwrap();
    wait(|| transfer_status(&a, &denied) == "failed");
    let snapshot = a.snapshot();
    assert!(snapshot
        .transfers
        .iter()
        .find(|t| t.id == denied)
        .unwrap()
        .error
        .as_ref()
        .unwrap()
        .contains("blocked"));
    assert_eq!(
        b.snapshot().transfers.len(),
        1,
        "Denied offer must not allocate a receive transfer"
    );
    assert_eq!(
        std::fs::read_dir(root.path().join("B/received"))
            .unwrap()
            .count(),
        1,
        "Denied offer must not stage a part"
    );
    assert!(
        b.snapshot()
            .peers
            .iter()
            .find(|p| p.id == aid)
            .unwrap()
            .online
    );
    b.send_text(&aid, "outgoing still allowed", "text").unwrap();
    complete_file(&b, &a, &file);
    assert_eq!(
        a.snapshot().received_messages()[0].text,
        "outgoing still allowed"
    );
    assert!(a
        .snapshot()
        .transfers
        .iter()
        .find(|t| t.id == denied)
        .unwrap()
        .error
        .as_ref()
        .unwrap()
        .contains("blocked"));
    b.set_permission(&aid, "text", "allow").unwrap();
    b.set_permission(&aid, "files", "allow").unwrap();
    for kind in ["text", "link", "clipboard"] {
        a.send_text(&bid, &format!("allowed {kind}"), kind).unwrap();
    }
    complete_file(&a, &b, &file);
    assert_eq!(b.snapshot().received_messages().len(), 3);
    assert_eq!(
        std::fs::read(root.path().join("B/received/Check (1).txt")).unwrap(),
        b"checked file bytes"
    );
    a.stop();
    b.stop();
}

#[test]
fn blocked_settings_survive_restart_reconnect_and_offline_updates() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    b.set_permission(&aid, "files", "block").unwrap();
    b.set_permission(&aid, "text", "block").unwrap();
    a.stop();
    b.stop();
    drop(a);
    drop(b);
    std::thread::sleep(Duration::from_millis(60));
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    assert_eq!(
        permissions(&b, &aid),
        PeerPermissions {
            receive_files: false,
            receive_text: false,
            share_battery: false,
            ..Default::default()
        }
    );
    b.set_permission(&aid, "files", "allow").unwrap();
    assert!(permissions(&b, &aid).receive_files);
    b.set_permission(&aid, "files", "block").unwrap();
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    // connect() finishes TLS before each device's identity/session task finishes.
    // Check readiness on both ends before issuing an action from A.
    wait(|| {
        a.snapshot()
            .peers
            .iter()
            .any(|p| p.id == bid && p.online && p.paired)
            && b.snapshot()
                .peers
                .iter()
                .any(|p| p.id == aid && p.online && p.paired)
    });
    assert_eq!(
        permissions(&b, &aid),
        PeerPermissions {
            receive_files: false,
            receive_text: false,
            share_battery: false,
            ..Default::default()
        }
    );
    assert!(b.snapshot().pairing_requests.is_empty());
    a.send_text(&bid, "still blocked", "text").unwrap();
    let path = root.path().join("Restart.txt");
    std::fs::write(&path, b"blocked").unwrap();
    let id = a.send_file(&bid, &path).unwrap();
    wait(|| transfer_status(&a, &id) == "failed");
    assert!(b.snapshot().received_messages().is_empty());
    assert_eq!(
        std::fs::read_dir(root.path().join("B/received"))
            .unwrap()
            .count(),
        0
    );
    a.stop();
    b.stop();
}

#[test]
fn legacy_records_default_to_allow_and_invalid_updates_do_not_mutate() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    let bid = b.snapshot().local_device.id;
    assert!(a.set_permission(&bid, "files", "block").is_err());
    pair(&a, &b);
    a.stop();
    b.stop();
    drop(a);
    drop(b);
    std::thread::sleep(Duration::from_millis(60));
    let path = root.path().join("A/state/trusted.json");
    let mut legacy: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for record in legacy.as_object_mut().unwrap().values_mut() {
        record.as_object_mut().unwrap().remove("permissions");
    }
    std::fs::write(&path, serde_json::to_vec(&legacy).unwrap()).unwrap();
    let a = engine(root.path(), "A");
    assert_eq!(permissions(&a, &bid), PeerPermissions::default());
    for (permission, value) in [
        ("Files", "block"),
        ("unknown", "block"),
        ("text", "deny"),
        ("files", "Allow"),
    ] {
        assert!(a.set_permission(&bid, permission, value).is_err());
    }
    assert!(a.set_permission("missing-peer", "files", "block").is_err());
    assert_eq!(permissions(&a, &bid), PeerPermissions::default());
    a.set_permission(&bid, "files", "block").unwrap();
    assert!(!permissions(&a, &bid).receive_files);
    assert!(permissions(&a, &bid).receive_text);
    a.stop();
    let partial: PeerPermissions = serde_json::from_str(r#"{"receiveFiles":false}"#).unwrap();
    assert_eq!(
        partial,
        PeerPermissions {
            receive_files: false,
            receive_text: true,
            share_battery: false,
            ..Default::default()
        }
    );
}

#[test]
fn failed_persistence_keeps_previous_permissions_and_active_sharing() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let aid = a.snapshot().local_device.id;
    let path = root.path().join("B/state/trusted.json");
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let error = b
        .set_permission(&aid, "files", "block")
        .unwrap_err()
        .to_string();
    assert!(error.contains("previous setting is unchanged"));
    assert_eq!(permissions(&b, &aid), PeerPermissions::default());
    let file = root.path().join("Unchanged.txt");
    std::fs::write(&file, b"grant stays active").unwrap();
    complete_file(&a, &b, &file);
    assert_eq!(
        std::fs::read(root.path().join("B/received/Unchanged.txt")).unwrap(),
        b"grant stays active"
    );
    a.stop();
    b.stop();
}

#[test]
fn simultaneous_bidirectional_file_and_text_transfers_complete() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    let a_path = root.path().join("From A.bin");
    let b_path = root.path().join("From B.bin");
    let a_bytes = vec![17u8; 256 * 1024];
    let b_bytes = vec![231u8; 256 * 1024];
    std::fs::write(&a_path, &a_bytes).unwrap();
    std::fs::write(&b_path, &b_bytes).unwrap();
    let a_id = a.send_file(&bid, &a_path).unwrap();
    let b_id = b.send_file(&aid, &b_path).unwrap();
    a.send_text(&bid, "A to B", "clipboard").unwrap();
    b.send_text(&aid, "B to A", "text").unwrap();
    wait(|| {
        ["complete", "failed", "cancelled"].contains(&transfer_status(&a, &a_id).as_str())
            && ["complete", "failed", "cancelled"].contains(&transfer_status(&b, &b_id).as_str())
    });
    assert_eq!(
        transfer_status(&a, &a_id),
        "complete",
        "{:?}",
        a.snapshot().transfers
    );
    assert_eq!(
        transfer_status(&b, &b_id),
        "complete",
        "{:?}",
        b.snapshot().transfers
    );
    assert_eq!(
        std::fs::read(root.path().join("B/received/From A.bin")).unwrap(),
        a_bytes
    );
    assert_eq!(
        std::fs::read(root.path().join("A/received/From B.bin")).unwrap(),
        b_bytes
    );
    wait(|| {
        !a.snapshot().received_messages().is_empty() && !b.snapshot().received_messages().is_empty()
    });
    assert_eq!(a.snapshot().received_messages()[0].text, "B to A");
    assert_eq!(b.snapshot().received_messages()[0].text, "A to B");
    a.stop();
    b.stop();
}
