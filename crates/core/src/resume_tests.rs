// SPDX-License-Identifier: GPL-3.0-only
//! Resumable transfers between real engines on loopback: the receiver keeps
//! what arrived across a restart and the sender continues from there.
use super::*;

fn config(root: &Path, name: &str, port: u16) -> EngineConfig {
    EngineConfig {
        storage_dir: root.join(name).join("state"),
        receive_dir: root.join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        port,
        ..Default::default()
    }
}
fn until(limit: Duration, mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !predicate() {
        assert!(
            Instant::now() < deadline,
            "State did not settle within {limit:?}"
        );
        std::thread::sleep(Duration::from_millis(2));
    }
}
fn pair(a: &Arc<Engine>, b: &Arc<Engine>) {
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    until(Duration::from_secs(5), || {
        a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1
    });
    for e in [a, b] {
        let request = e.snapshot().pairing_requests[0].id.clone();
        e.approve_pairing(&request).unwrap();
    }
    until(Duration::from_secs(5), || {
        [a, b]
            .iter()
            .all(|e| e.snapshot().peers.iter().any(|p| p.paired && p.online))
    });
}
fn transfer(engine: &Engine, id: &str) -> Option<Transfer> {
    engine.snapshot().transfers.into_iter().find(|t| t.id == id)
}
fn partials(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with(".oneconnect-resume-"))
                })
                .collect()
        })
        .unwrap_or_default()
}
/// Generated content, large enough that a restart lands mid-transfer.
fn generated(root: &Path, bytes: usize) -> PathBuf {
    let path = root.join("video.bin");
    let data: Vec<u8> = (0..bytes).map(|i| (i % 251) as u8).collect();
    std::fs::write(&path, data).unwrap();
    path
}
fn ports() -> u16 {
    let seed = u16::from_le_bytes(uuid::Uuid::new_v4().as_bytes()[..2].try_into().unwrap());
    (0..500)
        .map(|attempt| 30_000 + (seed.wrapping_add(attempt * 41) % 9_000))
        .find(|base| {
            (0..2).all(|offset| std::net::TcpListener::bind(("127.0.0.1", base + offset)).is_ok())
        })
        .expect("a free port block")
}
/// A sender and a receiver that accepts its files automatically.
fn pair_for_files(root: &Path, port: u16) -> (Arc<Engine>, Arc<Engine>, String, String) {
    let a = Engine::start(config(root, "A", port)).unwrap();
    let b = Engine::start(config(root, "B", port + 1)).unwrap();
    let (aid, bid) = (a.snapshot().local_device.id, b.snapshot().local_device.id);
    pair(&a, &b);
    b.set_permission(&aid, "files", "allow").unwrap();
    until(Duration::from_secs(5), || {
        a.snapshot().peers.iter().any(|p| {
            p.id == bid
                && p.capabilities
                    .as_ref()
                    .is_some_and(|c| c.contains_key("files.resume"))
        })
    });
    (a, b, aid, bid)
}

#[test]
fn a_restart_mid_transfer_resumes_from_what_arrived_and_publishes_the_exact_file() {
    let root = tempfile::tempdir().unwrap();
    let port = ports();
    let (a, b, aid, bid) = pair_for_files(root.path(), port);
    let size = 48 * 1024 * 1024;
    let source = generated(root.path(), size);
    let id = a.send_file(&bid, &source).unwrap();
    until(Duration::from_secs(20), || {
        transfer(&b, &id).is_some_and(|t| t.transferred_bytes >= 4 * 1024 * 1024)
    });
    b.stop();
    // The receiver kept a prefix; the sender waits for it rather than failing.
    let kept = partials(&root.path().join("B/received"));
    assert_eq!(kept.len(), 1, "{kept:?}");
    let prefix = std::fs::metadata(&kept[0]).unwrap().len();
    assert!(
        prefix > 0 && prefix < size as u64,
        "kept {prefix} of {size}"
    );
    until(Duration::from_secs(5), || {
        transfer(&a, &id).is_some_and(|t| t.status == "queued")
    });
    let b = Engine::start(config(root.path(), "B", port + 1)).unwrap();
    until(Duration::from_secs(30), || {
        transfer(&a, &id).is_some_and(|t| t.status == "complete")
    });
    let resumed = transfer(&b, &id).unwrap();
    assert_eq!(resumed.status, "complete");
    assert_eq!(resumed.peer_id, aid);
    let saved = root.path().join("B/received/video.bin");
    assert_eq!(
        std::fs::read(saved).unwrap(),
        std::fs::read(&source).unwrap()
    );
    assert!(partials(&root.path().join("B/received")).is_empty());
    a.stop();
    b.stop();
}

#[test]
fn a_send_waiting_for_its_device_can_be_cancelled_and_never_resumes() {
    let root = tempfile::tempdir().unwrap();
    let port = ports();
    let (a, b, _, bid) = pair_for_files(root.path(), port);
    let source = generated(root.path(), 48 * 1024 * 1024);
    let id = a.send_file(&bid, &source).unwrap();
    until(Duration::from_secs(20), || {
        transfer(&b, &id).is_some_and(|t| t.transferred_bytes > 0)
    });
    b.stop();
    until(Duration::from_secs(5), || {
        transfer(&a, &id).is_some_and(|t| t.status == "queued")
    });
    a.cancel_transfer(&id).unwrap();
    let b = Engine::start(config(root.path(), "B", port + 1)).unwrap();
    until(Duration::from_secs(5), || {
        b.snapshot()
            .peers
            .iter()
            .any(|p| p.id == a.snapshot().local_device.id && p.online)
    });
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(transfer(&a, &id).unwrap().status, "cancelled");
    // The row kept from before the restart stays failed; nothing arrived.
    let left = transfer(&b, &id);
    assert!(
        left.as_ref().is_none_or(|t| t.status == "failed"),
        "{left:?}"
    );
    assert!(!root.path().join("B/received/video.bin").exists());
    a.stop();
    b.stop();
}

#[test]
fn forgetting_a_device_removes_what_it_left_and_a_bad_prefix_is_never_published() {
    let root = tempfile::tempdir().unwrap();
    let port = ports();
    let (a, b, aid, bid) = pair_for_files(root.path(), port);
    let size = 48 * 1024 * 1024;
    let source = generated(root.path(), size);
    let id = a.send_file(&bid, &source).unwrap();
    until(Duration::from_secs(20), || {
        transfer(&b, &id).is_some_and(|t| t.transferred_bytes >= 4 * 1024 * 1024)
    });
    b.stop();
    let received = root.path().join("B/received");
    let kept = partials(&received);
    assert_eq!(kept.len(), 1);
    // Damage the kept prefix: the whole file is hashed again before publishing.
    let mut damaged = std::fs::read(&kept[0]).unwrap();
    damaged[0] ^= 0xff;
    std::fs::write(&kept[0], damaged).unwrap();
    let b = Engine::start(config(root.path(), "B", port + 1)).unwrap();
    until(Duration::from_secs(30), || {
        transfer(&a, &id).is_some_and(|t| t.status == "failed")
    });
    assert!(!received.join("video.bin").exists());
    // A fresh interrupted attempt leaves a prefix that forgetting removes.
    let again = a.send_file(&bid, &source).unwrap();
    until(Duration::from_secs(20), || {
        transfer(&b, &again).is_some_and(|t| t.transferred_bytes > 0)
    });
    a.stop();
    until(Duration::from_secs(5), || !partials(&received).is_empty());
    b.unpair(&aid).unwrap();
    assert!(partials(&received).is_empty());
    b.stop();
}
