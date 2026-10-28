// SPDX-License-Identifier: GPL-3.0-only
use oneconnect_core::{Engine, EngineConfig, MediaStatus};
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

#[test]
fn library_is_opt_in_and_only_serves_published_copies() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    let original = root.path().join("photo.png");
    std::fs::write(&original, b"original photo bytes").unwrap();
    let item = a.add_shared_file(&original).unwrap();
    assert!(a.snapshot().shared_items[0].photo);
    std::fs::write(&original, b"changed source").unwrap();
    b.browse_library(&aid, 0).unwrap();
    wait(|| b.snapshot().libraries.first().is_some_and(|p| !p.loading));
    assert!(b.snapshot().libraries[0].error.is_some());
    a.set_permission(&bid, "library", "allow").unwrap();
    std::thread::sleep(Duration::from_millis(120));
    b.browse_library(&aid, 0).unwrap();
    wait(|| b.snapshot().libraries.first().is_some_and(|p| !p.loading));
    assert_eq!(b.snapshot().libraries[0].items[0].id, item);
    assert!(a.remove_shared_file("../outside").is_err());
    assert!(b.download_shared_file(&aid, "../outside").is_err());
    std::thread::sleep(Duration::from_millis(120));
    b.download_shared_file(&aid, &item).unwrap();
    wait(|| {
        b.snapshot()
            .transfers
            .iter()
            .any(|t| t.direction == "receive" && t.status == "complete")
    });
    assert_eq!(
        std::fs::read(root.path().join("B/received/photo.png")).unwrap(),
        b"original photo bytes"
    );
    b.set_permission(&aid, "files", "block").unwrap();
    assert!(b.download_shared_file(&aid, &item).is_err());
    a.remove_shared_file(&item).unwrap();
    assert!(a.snapshot().shared_items.is_empty());
    assert_eq!(std::fs::read(original).unwrap(), b"changed source");
    a.stop();
    b.stop();
}

#[test]
fn clipboard_sync_requires_both_grants_and_manual_clipboard_keeps_its_kind() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    assert!(a.send_text(&bid, "copy", "clipboardSync").is_err());
    a.set_permission(&bid, "clipboard", "allow").unwrap();
    a.send_text(&bid, "ignored", "clipboardSync").unwrap();
    a.send_text(&bid, "manual", "clipboard").unwrap();
    wait(|| {
        b.snapshot()
            .received_messages()
            .iter()
            .any(|m| m.text == "manual")
    });
    assert_eq!(b.snapshot().received_messages().len(), 1);
    assert_eq!(b.snapshot().received_messages()[0].kind, "clipboard");
    b.set_permission(&aid, "clipboard", "allow").unwrap();
    a.send_text(&bid, "synced", "clipboardSync").unwrap();
    wait(|| {
        b.snapshot()
            .messages
            .iter()
            .any(|m| m.kind == "clipboardSync")
    });
    b.set_permission(&aid, "clipboard", "block").unwrap();
    a.send_text(&bid, "blocked", "clipboardSync").unwrap();
    a.send_text(&bid, "barrier", "text").unwrap();
    wait(|| {
        b.snapshot()
            .received_messages()
            .iter()
            .any(|m| m.text == "barrier")
    });
    assert!(!b
        .snapshot()
        .received_messages()
        .iter()
        .any(|m| m.text == "blocked"));
    a.stop();
    b.stop();
}

#[test]
fn remote_media_round_trip_checks_consent_player_and_supported_actions() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    let status = MediaStatus {
        session_id: "test-player".into(),
        title: "Test video".into(),
        artist: "Test".into(),
        playing: true,
        position_ms: 1000,
        duration_ms: 90000,
        actions: vec!["play".into(), "pause".into(), "seek".into()],
    };
    assert!(!a.snapshot().peers[0].permissions.share_media);
    a.set_permission(&bid, "media", "allow").unwrap();
    a.update_local_media(Some(status)).unwrap();
    wait(|| !b.snapshot().media.is_empty());
    assert_eq!(b.snapshot().media[0].status.title, "Test video");
    assert!(b
        .send_media_command(&aid, "wrong-player", "pause", 0)
        .is_err());
    assert!(b
        .send_media_command(&aid, "test-player", "next", 0)
        .is_err());
    assert!(b
        .send_media_command(&aid, "test-player", "seek", 90001)
        .is_err());
    b.send_media_command(&aid, "test-player", "pause", 0)
        .unwrap();
    let mut command = None;
    wait(|| {
        command = a.take_media_commands().into_iter().next();
        command.is_some()
    });
    let command = command.unwrap();
    assert!(a.media_command_allowed(&command));
    a.finish_media_command(&command, Some("Player rejected command".into()));
    wait(|| b.snapshot().media[0].error.is_some());
    a.set_permission(&bid, "media", "block").unwrap();
    assert!(!a.media_command_allowed(&command));
    wait(|| b.snapshot().media.is_empty());
    a.stop();
    b.stop();
}

#[test]
fn multiple_library_items_survive_engine_restart_and_removal() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let first = root.path().join("first.txt");
    let second = root.path().join("second.png");
    std::fs::write(&first, b"first").unwrap();
    std::fs::write(&second, b"second").unwrap();
    let id = a.add_shared_file(&first).unwrap();
    a.add_shared_file(&second).unwrap();
    assert_eq!(a.snapshot().shared_items.len(), 2);
    a.stop();
    drop(a);
    std::thread::sleep(Duration::from_millis(80));
    let a = engine(root.path(), "A");
    assert_eq!(a.snapshot().shared_items.len(), 2);
    a.remove_shared_file(&id).unwrap();
    assert_eq!(a.snapshot().shared_items.len(), 1);
    a.stop();
}

#[test]
fn legacy_shared_copies_migrate_before_identity_storage_is_hardened() {
    let root = tempfile::tempdir().unwrap();
    let storage = root.path().join("A/state");
    let id = "009b55b0-20a1-46bd-80c0-435df156af32";
    let directory = storage.join("shared").join(id);
    std::fs::create_dir_all(&directory).unwrap();
    std::fs::write(directory.join("legacy.txt"), b"preserve these bytes").unwrap();
    Engine::prepare_storage(&storage).unwrap();
    assert!(!storage.join("shared").exists());
    let a = engine(root.path(), "A");
    assert_eq!(a.snapshot().shared_items[0].id, id);
    assert_eq!(
        std::fs::read(
            storage
                .with_extension("shared")
                .join(format!("{id}-legacy.txt"))
        )
        .unwrap(),
        b"preserve these bytes"
    );
    a.stop();
}

#[test]
fn forgetting_and_pairing_again_requires_fresh_outgoing_grants() {
    let root = tempfile::tempdir().unwrap();
    let a = engine(root.path(), "A");
    let b = engine(root.path(), "B");
    pair(&a, &b);
    let aid = a.snapshot().local_device.id;
    let bid = b.snapshot().local_device.id;
    for feature in ["battery", "clipboard", "library", "media"] {
        a.set_permission(&bid, feature, "allow").unwrap();
        b.set_permission(&aid, feature, "allow").unwrap();
    }
    a.unpair(&bid).unwrap();
    wait(|| !b.snapshot().peers.iter().any(|p| p.id == aid && p.online));
    pair(&a, &b);
    for engine in [&a, &b] {
        let snapshot = engine.snapshot();
        let permissions = &snapshot
            .peers
            .iter()
            .find(|p| p.paired)
            .unwrap()
            .permissions;
        assert!(
            !permissions.share_battery
                && !permissions.sync_clipboard
                && !permissions.share_library
                && !permissions.share_media
        );
    }
    a.stop();
    b.stop();
}
