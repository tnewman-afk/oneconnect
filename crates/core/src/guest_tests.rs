// SPDX-License-Identifier: GPL-3.0-only
//! Guest sharing between real engines on loopback: only while the window is
//! open, only files, each asked about, and never a pairing or a grant.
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
    let deadline = Instant::now() + Duration::from_secs(20);
    while !predicate() {
        assert!(Instant::now() < deadline, "State did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn address(engine: &Engine) -> String {
    format!("127.0.0.1:{}", engine.snapshot().local_device.port)
}
fn row(engine: &Engine, id: &str) -> Transfer {
    engine
        .snapshot()
        .transfers
        .into_iter()
        .find(|t| t.id == id)
        .unwrap()
}
fn note(root: &Path) -> PathBuf {
    let path = root.join("note.txt");
    std::fs::write(&path, b"for you").unwrap();
    path
}

#[test]
fn a_guest_is_turned_away_unless_the_window_is_open() {
    let root = tempfile::tempdir().unwrap();
    let (guest, host) = (engine(root.path(), "Guest"), engine(root.path(), "Host"));
    let id = guest
        .send_as_guest(&address(&host), &note(root.path()))
        .unwrap();
    until(|| row(&guest, &id).status == "failed");
    assert!(row(&guest, &id)
        .error
        .unwrap()
        .contains("isn’t receiving from guests"));
    assert!(host.snapshot().file_offers.is_empty() && host.snapshot().pairing_requests.is_empty());
    guest.stop();
    host.stop();
}

#[test]
fn an_accepted_guest_file_arrives_without_pairing_and_a_declined_one_does_not() {
    let root = tempfile::tempdir().unwrap();
    let (guest, host) = (engine(root.path(), "Guest"), engine(root.path(), "Host"));
    let guest_id = guest.snapshot().local_device.id;
    host.open_guest_window().unwrap();
    assert!(host.snapshot().guest_until.is_some());
    let source = note(root.path());
    let id = guest.send_as_guest(&address(&host), &source).unwrap();
    until(|| host.snapshot().file_offers.len() == 1);
    let offer = host.snapshot().file_offers[0].clone();
    assert_eq!(
        (offer.file_name.as_str(), offer.guest_name.as_deref()),
        ("note.txt", Some("Guest"))
    );
    until(|| row(&guest, &id).status == "waiting");
    assert!(host.snapshot().pairing_requests.is_empty());
    host.answer_file_offer(&offer.id, true).unwrap();
    until(|| row(&guest, &id).status == "complete");
    assert_eq!(
        std::fs::read(root.path().join("Host/received/note.txt")).unwrap(),
        b"for you"
    );
    // Nothing about the guest is trusted or kept.
    assert!(!lock(&host.state).trusted.contains_key(&guest_id));
    assert!(host.snapshot().peers.iter().all(|p| !p.paired));
    let declined = guest.send_as_guest(&address(&host), &source).unwrap();
    until(|| host.snapshot().file_offers.len() == 1);
    let offer = host.snapshot().file_offers[0].id.clone();
    host.answer_file_offer(&offer, false).unwrap();
    until(|| row(&guest, &declined).status == "failed");
    assert_eq!(
        row(&guest, &declined).error.as_deref(),
        Some(offers::OFFER_DECLINED)
    );
    assert!(!root.path().join("Host/received/note (1).txt").exists());
    guest.stop();
    host.stop();
}

#[test]
fn a_guest_may_only_offer_files_and_closing_the_window_ends_it() {
    let root = tempfile::tempdir().unwrap();
    let (guest, host) = (engine(root.path(), "Guest"), engine(root.path(), "Host"));
    host.open_guest_window().unwrap();
    // Text is not something a guest can send: the session ends.
    let (_, mut stream) = guest
        .runtime
        .block_on(guest.guest_handshake(address(&host).parse().unwrap()))
        .unwrap();
    let ended = guest.runtime.block_on(async {
        protocol::write_frame(
            &mut stream,
            Frame::Control(Control::Text {
                id: uuid::Uuid::new_v4().to_string(),
                text: "hello".into(),
                kind: "text".into(),
            }),
        )
        .await
        .unwrap();
        loop {
            match tokio::time::timeout(Duration::from_secs(5), protocol::read_frame(&mut stream))
                .await
            {
                Ok(Ok(_)) => continue,
                Ok(Err(_)) => break true,
                Err(_) => break false,
            }
        }
    });
    assert!(ended, "a guest sending text must be cut off");
    assert!(host.snapshot().messages.is_empty());
    // An offer waiting for an answer ends when the window closes.
    let id = guest
        .send_as_guest(&address(&host), &note(root.path()))
        .unwrap();
    until(|| host.snapshot().file_offers.len() == 1);
    host.close_guest_window();
    assert!(host.snapshot().file_offers.is_empty() && host.snapshot().guest_until.is_none());
    until(|| row(&guest, &id).status == "failed");
    guest.stop();
    host.stop();
}

#[test]
fn empty_guest_files_are_verified_and_cancelling_withdraws_the_question() {
    let root = tempfile::tempdir().unwrap();
    let (guest, host) = (engine(root.path(), "Guest"), engine(root.path(), "Host"));
    host.open_guest_window().unwrap();
    let source = root.path().join("empty.txt");
    std::fs::write(&source, []).unwrap();
    let id = guest.send_as_guest(&address(&host), &source).unwrap();
    until(|| row(&guest, &id).status == "waiting");
    host.answer_file_offer(&id, true).unwrap();
    until(|| row(&guest, &id).status == "complete");
    assert_eq!(
        std::fs::metadata(root.path().join("Host/received/empty.txt"))
            .unwrap()
            .len(),
        0
    );
    until(|| lock(&host.state).sessions.is_empty());
    let second = guest.send_as_guest(&address(&host), &source).unwrap();
    until(|| row(&guest, &second).status == "waiting");
    guest.cancel_transfer(&second).unwrap();
    until(|| host.snapshot().file_offers.is_empty());
    assert!(host.answer_file_offer(&second, true).is_err());
    assert_eq!(row(&guest, &second).status, "cancelled");
    guest.stop();
    host.stop();
}

#[test]
fn expired_guest_consent_cannot_be_used_before_housekeeping() {
    let root = tempfile::tempdir().unwrap();
    let (guest, host) = (engine(root.path(), "Guest"), engine(root.path(), "Host"));
    host.open_guest_window().unwrap();
    let id = guest
        .send_as_guest(&address(&host), &note(root.path()))
        .unwrap();
    until(|| row(&guest, &id).status == "waiting");
    lock(&host.state).guest_until = Some(Instant::now());
    assert!(host.answer_file_offer(&id, true).is_err());
    assert!(lock(&host.state).accepted_offers.is_empty());
    host.expire_guest_window();
    assert!(!root.path().join("Host/received/note.txt").exists());
    guest.stop();
    host.stop();
}

#[test]
fn a_paired_device_cannot_come_in_as_a_guest() {
    let root = tempfile::tempdir().unwrap();
    let (a, b) = (engine(root.path(), "A"), engine(root.path(), "B"));
    a.connect(&address(&b)).unwrap();
    until(|| a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1);
    for e in [&a, &b] {
        let request = e.snapshot().pairing_requests[0].id.clone();
        e.approve_pairing(&request).unwrap();
    }
    let aid = a.snapshot().local_device.id;
    until(|| {
        b.snapshot()
            .peers
            .iter()
            .any(|p| p.id == aid && p.paired && p.online)
    });
    b.open_guest_window().unwrap();
    let id = a.send_as_guest(&address(&b), &note(root.path())).unwrap();
    until(|| row(&a, &id).status == "failed");
    assert!(b.snapshot().file_offers.is_empty());
    a.stop();
    b.stop();
}
