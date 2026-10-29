// SPDX-License-Identifier: GPL-3.0-only
//! Activity history: sealed at rest, kept across restarts, never clipboard.
use super::*;

fn engine(storage: &Path) -> Arc<Engine> {
    Engine::start(EngineConfig {
        storage_dir: storage.join("state"),
        receive_dir: storage.join("received"),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })
    .unwrap()
}
fn message(id: &str, kind: &str, at: u64) -> Message {
    Message {
        id: id.into(),
        peer_id: "peer".into(),
        text: format!("{id} text"),
        kind: kind.into(),
        received_at: at,
        direction: "receive".into(),
        delivery: None,
    }
}
fn transfer(id: &str, status: &str, at: u64) -> Transfer {
    Transfer {
        id: id.into(),
        peer_id: "peer".into(),
        file_name: format!("{id}.pdf"),
        total_bytes: 10,
        transferred_bytes: 10,
        direction: "receive".into(),
        status: status.into(),
        error: None,
        started_at: at,
        folder: None,
    }
}
fn ids(snapshot: &Snapshot) -> (Vec<String>, Vec<String>) {
    (
        snapshot.messages.iter().map(|m| m.id.clone()).collect(),
        snapshot.transfers.iter().map(|t| t.id.clone()).collect(),
    )
}

#[test]
fn sealed_history_opens_only_with_the_same_device_key() {
    let sealed = history::seal(b"device key", b"Meeting moved to 4").unwrap();
    assert!(!sealed
        .windows(b"Meeting".len())
        .any(|window| window == b"Meeting"));
    assert_eq!(
        history::open(b"device key", &sealed).unwrap(),
        b"Meeting moved to 4"
    );
    assert!(history::open(b"another key", &sealed).is_err());
    let mut tampered = sealed.clone();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(history::open(b"device key", &tampered).is_err());
}

#[test]
fn activity_survives_a_restart_without_clipboard_or_old_items() {
    let root = tempfile::tempdir().unwrap();
    let now = now();
    let first = engine(root.path());
    assert_eq!(
        first.snapshot().history_retention_days,
        DEFAULT_RETENTION_DAYS
    );
    {
        let mut state = lock(&first.state);
        for m in [
            message("text", "text", now),
            message("link", "link", now),
            message("clip", "clipboard", now),
            message("sync", "clipboardSync", now),
            message("old", "text", now - 8 * 86_400),
        ] {
            Engine::record_message(&mut state, m);
        }
        state.snapshot.transfers = vec![
            transfer("done", "complete", now),
            transfer("busy", "receiving", now),
        ];
        state.touch();
    }
    first.flush_history();
    let stored = std::fs::read(root.path().join("state/history.bin")).unwrap();
    assert!(!stored.windows(4).any(|window| window == b"text"));
    first.stop();
    drop(first);

    let second = engine(root.path());
    // Stopping ended the unfinished transfer; it is kept as failed, truthfully.
    assert_eq!(
        ids(&second.snapshot()),
        (
            vec!["text".into(), "link".into()],
            vec!["done".into(), "busy".into()]
        )
    );
    assert_eq!(second.snapshot().transfers[1].status, "failed");
    second.stop();
}

#[test]
fn until_restart_deletes_stored_activity_and_clear_removes_it() {
    let root = tempfile::tempdir().unwrap();
    let first = engine(root.path());
    {
        let mut state = lock(&first.state);
        Engine::record_message(&mut state, message("text", "text", now()));
        state.touch();
    }
    first.flush_history();
    assert!(root.path().join("state/history.bin").exists());
    first.clear_history().unwrap();
    assert!(first.snapshot().messages.is_empty());
    assert!(!root.path().join("state/history.bin").exists());

    {
        let mut state = lock(&first.state);
        Engine::record_message(&mut state, message("again", "text", now()));
        state.touch();
    }
    first.flush_history();
    first.set_history_retention(0).unwrap();
    assert!(!root.path().join("state/history.bin").exists());
    assert!(first.set_history_retention(3).is_err());
    first.stop();
    drop(first);

    let second = engine(root.path());
    assert_eq!(second.snapshot().history_retention_days, 0);
    assert!(second.snapshot().messages.is_empty());
    second.stop();
}
