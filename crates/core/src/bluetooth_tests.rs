// SPDX-License-Identifier: GPL-3.0-only
//! Bluetooth sessions: same pairing and identity as Wi‑Fi, no address
//! learned, large files held back, and the loopback bridge's token.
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
    let deadline = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        assert!(Instant::now() < deadline, "Bluetooth state did not settle");
        std::thread::sleep(Duration::from_millis(10));
    }
}
fn pair_over(a: &Arc<Engine>, b: &Arc<Engine>) {
    until(|| a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1);
    for e in [a, b] {
        let request = e.snapshot().pairing_requests[0].id.clone();
        e.approve_pairing(&request).unwrap();
    }
    until(|| {
        [a, b]
            .iter()
            .all(|e| e.snapshot().peers.iter().any(|p| p.paired && p.online))
    });
}

#[test]
fn a_bluetooth_stream_pairs_talks_and_holds_back_large_files() {
    let root = tempfile::tempdir().unwrap();
    let (pc, phone) = (engine(root.path(), "PC"), engine(root.path(), "Phone"));
    let phone_id = phone.snapshot().local_device.id;
    let (pc_end, phone_end) = tokio::io::duplex(64 * 1024);
    phone.attach_bluetooth(phone_end, false);
    pc.attach_bluetooth(pc_end, true);
    pair_over(&pc, &phone);
    let seen = pc
        .snapshot()
        .peers
        .into_iter()
        .find(|p| p.id == phone_id)
        .unwrap();
    assert_eq!(seen.via.as_deref(), Some("bluetooth"));
    assert!(seen.address.is_empty() && seen.addresses.is_empty());
    pc.send_text(&phone_id, "no Wi‑Fi here", "text").unwrap();
    until(|| {
        phone
            .snapshot()
            .received_messages()
            .iter()
            .any(|m| m.text == "no Wi‑Fi here")
    });
    // A small file goes; a large one waits for Wi‑Fi.
    let small = root.path().join("note.txt");
    std::fs::write(&small, b"hello").unwrap();
    pc.send_file(&phone_id, &small).unwrap();
    let large = root.path().join("film.bin");
    std::fs::File::create(&large)
        .unwrap()
        .set_len(BLUETOOTH_FILE_LIMIT + 1)
        .unwrap();
    let refused = pc.send_file(&phone_id, &large).unwrap_err().to_string();
    assert!(refused.contains("Wi‑Fi"), "{refused}");
    pc.stop();
    phone.stop();
}

#[test]
fn the_bridge_takes_only_the_platform_that_knows_its_token() {
    let root = tempfile::tempdir().unwrap();
    let (pc, phone) = (engine(root.path(), "PC"), engine(root.path(), "Phone"));
    let (port, token) = phone.bluetooth_bridge(false).unwrap();
    assert_eq!(token.len(), 64);
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    // Someone else on the phone gets there first with the wrong token: dropped.
    runtime.block_on(async {
        let mut intruder = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        intruder.write_all(&[0u8; 32]).await.unwrap();
        let mut byte = [0u8; 1];
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(5), intruder.read(&mut byte))
                .await
                .unwrap()
                .unwrap(),
            0
        );
    });
    // The platform with the token bridges a stream that the PC dials over.
    let bridge = runtime.block_on(async {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream
            .write_all(&hex::decode(&token).unwrap())
            .await
            .unwrap();
        stream
    });
    pc.attach_bluetooth(bridge, true);
    pair_over(&pc, &phone);
    assert!(phone
        .snapshot()
        .peers
        .iter()
        .any(|p| p.via.as_deref() == Some("bluetooth")));
    pc.stop();
    phone.stop();
}

#[test]
fn wi_fi_is_kept_when_bluetooth_arrives_for_a_connected_device() {
    let root = tempfile::tempdir().unwrap();
    let (pc, phone) = (engine(root.path(), "PC"), engine(root.path(), "Phone"));
    let phone_id = phone.snapshot().local_device.id;
    let address = format!("127.0.0.1:{}", phone.snapshot().local_device.port);
    pc.connect(&address).unwrap();
    pair_over(&pc, &phone);
    let via = |e: &Arc<Engine>, id: &str| {
        e.snapshot()
            .peers
            .into_iter()
            .find(|p| p.id == id)
            .and_then(|p| p.via)
    };
    assert_eq!(via(&pc, &phone_id).as_deref(), Some("lan"));
    let (pc_end, phone_end) = tokio::io::duplex(64 * 1024);
    phone.attach_bluetooth(phone_end, false);
    pc.attach_bluetooth(pc_end, true);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(via(&pc, &phone_id).as_deref(), Some("lan"));
    pc.send_text(&phone_id, "still on Wi‑Fi", "text").unwrap();
    until(|| {
        phone
            .snapshot()
            .received_messages()
            .iter()
            .any(|m| m.text == "still on Wi‑Fi")
    });
    pc.stop();
    phone.stop();
}
