// SPDX-License-Identifier: GPL-3.0-only
//! Ask before receiving and Send later, between two real loopback engines.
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
    let deadline = Instant::now() + Duration::from_secs(10);
    while !predicate() {
        assert!(Instant::now() < deadline, "State did not settle");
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
        a.snapshot()
            .peers
            .iter()
            .any(|p| p.paired && p.online && p.capabilities.is_some())
            && b.snapshot()
                .peers
                .iter()
                .any(|p| p.paired && p.online && p.capabilities.is_some())
    });
}
fn file(root: &Path, name: &str) -> PathBuf {
    let path = root.join(name);
    std::fs::write(&path, b"quarterly numbers").unwrap();
    path
}
fn status(engine: &Engine, id: &str) -> String {
    engine.transfer_status(id)
}

#[test]
fn an_offer_cannot_be_replaced_and_revoking_files_dismisses_it() {
    let root = tempfile::tempdir().unwrap();
    let (a, b) = (engine(root.path(), "A"), engine(root.path(), "B"));
    pair(&a, &b);
    let sender = a.snapshot().local_device.id;
    b.set_permission(&sender, "files", "ask").unwrap();
    let id = a
        .send_file(
            &b.snapshot().local_device.id,
            &file(root.path(), "report.pdf"),
        )
        .unwrap();
    until(|| status(&a, &id) == "waiting");
    assert!(!Engine::hold_offer(
        &mut lock(&b.state),
        "other",
        &id,
        "other.pdf",
        0,
        "",
        None
    ));
    assert_eq!(b.snapshot().file_offers[0].peer_id, sender);
    b.set_permission(&sender, "files", "block").unwrap();
    assert!(b.snapshot().file_offers.is_empty());
    assert!(b.answer_file_offer(&id, true).is_err());
    until(|| status(&a, &id) == "failed");
    a.stop();
    b.stop();
}

#[test]
fn ask_each_time_waits_for_accept_then_receives() {
    let root = tempfile::tempdir().unwrap();
    let sender = engine(root.path(), "Laptop");
    let receiver = engine(root.path(), "Phone");
    pair(&sender, &receiver);
    let sender_id = sender.snapshot().local_device.id;
    let receiver_id = receiver.snapshot().local_device.id;
    receiver.set_permission(&sender_id, "files", "ask").unwrap();
    assert!(receiver
        .snapshot()
        .peers
        .iter()
        .any(|p| p.id == sender_id && p.permissions.receive_files && p.permissions.ask_files));

    let id = sender
        .send_file(&receiver_id, &file(root.path(), "report.pdf"))
        .unwrap();
    until(|| receiver.snapshot().file_offers.len() == 1);
    let offer = receiver.snapshot().file_offers[0].clone();
    assert_eq!(
        (offer.file_name.as_str(), offer.size, offer.peer_id.as_str()),
        ("report.pdf", 17, sender_id.as_str())
    );
    // Nothing is written until the person accepts, and the sender knows it is waiting.
    until(|| status(&sender, &id) == "waiting");
    assert!(receiver.snapshot().transfers.is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(status(&sender, &id), "waiting");

    receiver.answer_file_offer(&offer.id, true).unwrap();
    until(|| status(&sender, &id) == "complete");
    until(|| {
        receiver
            .snapshot()
            .transfers
            .iter()
            .any(|t| t.id == id && t.status == "complete")
    });
    assert!(receiver.snapshot().file_offers.is_empty());
    assert_eq!(
        std::fs::read(root.path().join("Phone/received/report.pdf")).unwrap(),
        b"quarterly numbers"
    );
    sender.stop();
    receiver.stop();
}

#[test]
fn declining_an_offer_fails_the_send_with_a_reason_and_writes_nothing() {
    let root = tempfile::tempdir().unwrap();
    let sender = engine(root.path(), "Laptop");
    let receiver = engine(root.path(), "Phone");
    pair(&sender, &receiver);
    let sender_id = sender.snapshot().local_device.id;
    let receiver_id = receiver.snapshot().local_device.id;
    receiver.set_permission(&sender_id, "files", "ask").unwrap();
    let id = sender
        .send_file(&receiver_id, &file(root.path(), "report.pdf"))
        .unwrap();
    until(|| receiver.snapshot().file_offers.len() == 1);
    receiver.answer_file_offer(&id, false).unwrap();
    until(|| status(&sender, &id) == "failed");
    let failed = sender
        .snapshot()
        .transfers
        .into_iter()
        .find(|t| t.id == id)
        .unwrap();
    assert_eq!(failed.error.as_deref(), Some(offers::OFFER_DECLINED));
    assert!(std::fs::read_dir(root.path().join("Phone/received"))
        .unwrap()
        .next()
        .is_none());
    assert!(receiver.answer_file_offer(&id, true).is_err());
    // Back to accepting automatically: no question asked.
    receiver
        .set_permission(&sender_id, "files", "allow")
        .unwrap();
    let next = sender
        .send_file(&receiver_id, &file(root.path(), "notes.txt"))
        .unwrap();
    until(|| status(&sender, &next) == "complete");
    assert!(receiver.snapshot().file_offers.is_empty());
    sender.stop();
    receiver.stop();
}

#[test]
fn text_for_an_offline_device_waits_survives_a_restart_and_sends_on_reconnect() {
    let root = tempfile::tempdir().unwrap();
    let laptop = engine(root.path(), "Laptop");
    let phone = engine(root.path(), "Phone");
    pair(&laptop, &phone);
    let phone_id = phone.snapshot().local_device.id;
    phone.stop();
    drop(phone);
    until(|| {
        laptop
            .snapshot()
            .peers
            .iter()
            .any(|p| p.id == phone_id && !p.online)
    });

    let id = laptop
        .send_text(&phone_id, "https://example.com/recipe", "link")
        .unwrap();
    let queued = laptop
        .snapshot()
        .messages
        .into_iter()
        .find(|m| m.id == id)
        .unwrap();
    assert_eq!(queued.delivery.as_deref(), Some("queued"));
    assert!(laptop
        .send_text(&phone_id, "sync", "clipboardSync")
        .is_err());
    let sealed = std::fs::read(root.path().join("Laptop/state/outbox.bin")).unwrap();
    assert!(!sealed.windows(7).any(|w| w == b"example"));

    // The queue survives a restart of the sender too.
    laptop.stop();
    drop(laptop);
    let laptop = engine(root.path(), "Laptop");
    let phone = engine(root.path(), "Phone");
    laptop.connect(&address(&phone)).unwrap();
    until(|| {
        phone
            .snapshot()
            .messages
            .iter()
            .any(|m| m.id == id && m.text == "https://example.com/recipe")
    });
    until(|| {
        laptop
            .snapshot()
            .messages
            .iter()
            .any(|m| m.id == id && m.delivery.as_deref() == Some("delivered"))
    });
    assert!(!root.path().join("Laptop/state/outbox.bin").exists());
    laptop.stop();
    phone.stop();
}
