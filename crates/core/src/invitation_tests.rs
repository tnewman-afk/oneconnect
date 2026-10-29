// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};

struct Fixture {
    engines: Vec<Arc<Engine>>,
    root: tempfile::TempDir,
}
impl Fixture {
    fn new() -> Self {
        Self {
            engines: vec![],
            root: tempfile::tempdir().unwrap(),
        }
    }
    fn engine(&mut self, name: &str) -> Arc<Engine> {
        let engine = Engine::start(EngineConfig {
            storage_dir: self.root.path().join(name),
            receive_dir: self.root.path().join(format!("{name}-inbox")),
            name: name.into(),
            bind_address: "127.0.0.1".into(),
            ..Default::default()
        })
        .unwrap();
        self.engines.push(engine.clone());
        engine
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        for engine in &self.engines {
            engine.stop();
        }
    }
}
fn until(mut predicate: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while !predicate() {
        assert!(Instant::now() < deadline, "Invitation state did not settle");
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn create(issuer: &Engine) -> PairingInvitation {
    issuer
        .create_pairing_invitation(vec![format!(
            "10.0.2.2:{}",
            issuer.snapshot().local_device.port
        )])
        .unwrap()
}
fn routed(payload: &str, issuer: &Engine) -> Invitation {
    // Public parsing still rejects loopback. Substitute only the test transport
    // after validation so real TLS peers can run without changing host adapters.
    let mut invitation = Invitation::parse(payload).unwrap();
    invitation.endpoints = vec![format!("127.0.0.1:{}", issuer.snapshot().local_device.port)];
    invitation
}
fn connect(client: &Arc<Engine>, invitation: Invitation) -> Result<ConnectReceipt> {
    client
        .runtime
        .block_on(client.clone().connect_invitation(invitation))
}
fn encode(text: &[u8]) -> String {
    format!("{INVITATION_PREFIX}{}", URL_SAFE_NO_PAD.encode(text))
}

#[test]
fn invitation_parser_is_bounded_canonical_and_rejects_non_host_targets() {
    let value = json_value();
    assert!(Invitation::parse(&encode(&serde_json::to_vec(&value).unwrap())).is_ok());
    for address in [
        "localhost:53317",
        "0.0.0.0:1",
        "0.1.2.3:1",
        "127.0.0.1:1",
        "169.254.1.2:1",
        "224.0.0.1:1",
        "240.0.0.1:1",
        "255.255.255.255:1",
        "[::1]:1",
        "10.0.2.2:0",
        "010.0.2.2:53317",
    ] {
        let mut invalid = value.clone();
        invalid["endpoints"] = serde_json::json!([address]);
        assert!(Invitation::parse(&encode(&serde_json::to_vec(&invalid).unwrap())).is_err());
    }
    for change in [
        serde_json::json!({"extra":true}),
        serde_json::json!({"secret":"c".repeat(65)}),
        serde_json::json!({"issuer":"A".repeat(64)}),
        serde_json::json!({"endpoints":[]}),
        serde_json::json!({"endpoints":["10.0.2.2:1","10.0.2.2:1"]}),
        serde_json::json!({"endpoints":["10.0.2.2:1","10.0.2.3:1","10.0.2.4:1","10.0.2.5:1","10.0.2.6:1"]}),
    ] {
        let mut invalid = value.clone();
        for (key, field) in change.as_object().unwrap() {
            invalid[key] = field.clone();
        }
        assert!(Invitation::parse(&encode(&serde_json::to_vec(&invalid).unwrap())).is_err());
    }
    let duplicate =
        serde_json::to_string(&value)
            .unwrap()
            .replacen("{", "{\"id\":\"duplicate\",", 1);
    assert!(Invitation::parse(&encode(duplicate.as_bytes())).is_err());
    assert!(Invitation::parse(&"x".repeat(MAX_INVITATION_BYTES + 1)).is_err());
    assert!(Invitation::parse(&format!(
        "{}=",
        encode(&serde_json::to_vec(&value).unwrap())
    ))
    .is_err());
}
fn json_value() -> serde_json::Value {
    serde_json::json!({"issuer":"a".repeat(64),"id":"b".repeat(32),
    "secret":"c".repeat(64),"endpoints":["10.0.2.2:53317"],"expiresAt":1})
}

#[test]
fn codes_replace_revoke_and_expire_without_appearing_in_snapshots() {
    let mut fixture = Fixture::new();
    let issuer = fixture.engine("issuer");
    let first = create(&issuer);
    let first_claim = Invitation::parse(&first.payload).unwrap().claim();
    let second = create(&issuer);
    let mut claim = Invitation::parse(&second.payload).unwrap().claim();
    assert_ne!(first.id, second.id);
    assert!(
        second.modules.len() <= 129
            && second
                .modules
                .iter()
                .all(|row| row.len() == second.modules.len()
                    && row.bytes().all(|v| v == b'0' || v == b'1'))
    );
    let snapshot = serde_json::to_string(&issuer.snapshot()).unwrap();
    assert!(!snapshot.contains(&claim.secret) && !snapshot.contains(&second.payload));
    assert!(!format!("{claim:?}").contains(&claim.secret));
    issuer.revoke_pairing_invitation(&first.id);
    assert!(Engine::consume_invitation(&mut lock(&issuer.state), &first_claim).is_err());
    let secret = claim.secret.clone();
    claim
        .secret
        .replace_range(..1, if secret.starts_with('0') { "1" } else { "0" });
    assert!(Engine::consume_invitation(&mut lock(&issuer.state), &claim).is_err());
    claim.secret = secret;
    lock(&issuer.state).invitation.as_mut().unwrap().deadline =
        Instant::now() - Duration::from_secs(1);
    assert!(Engine::consume_invitation(&mut lock(&issuer.state), &claim).is_err());
    let third = create(&issuer);
    issuer.revoke_pairing_invitation(&third.id);
    assert!(Engine::consume_invitation(
        &mut lock(&issuer.state),
        &Invitation::parse(&third.payload).unwrap().claim()
    )
    .is_err());
    create(&issuer);
    issuer.stop();
    assert!(lock(&issuer.state).invitation.is_none());
    let restarted = fixture.engine("issuer");
    assert!(lock(&restarted.state).invitation.is_none());
}

#[test]
fn invitation_receipt_binds_the_exact_peer_and_only_the_scanner_consents() {
    let mut fixture = Fixture::new();
    let issuer = fixture.engine("issuer");
    let client = fixture.engine("client");
    let code = create(&issuer);
    let receipt = connect(&client, routed(&code.payload, &issuer)).unwrap();
    let matched = issuer.snapshot().invitation_match.unwrap();
    assert_eq!(matched.invitation_id, code.id);
    assert_eq!(matched.peer_id, client.identity.id);
    assert_eq!(matched.session_id, receipt.session_id);
    assert_eq!(receipt.peer_id, issuer.identity.id);
    assert!(!receipt.paired);
    // Both requests say they came from a code, so neither shows a comparison.
    let shown = issuer.snapshot().pairing_requests;
    assert!(shown.len() == 1 && shown[0].from_code && !shown[0].approved_locally);
    let scanned = client.snapshot().pairing_requests;
    assert!(scanned.len() == 1 && scanned[0].from_code && scanned[0].approved_locally);
    assert_eq!(Some(&scanned[0].id), receipt.pairing_request_id.as_ref());
    // The scanner's consent alone never pairs: the showing device must approve.
    std::thread::sleep(Duration::from_millis(100));
    assert!(issuer.snapshot().peers.iter().all(|p| !p.paired));
    assert!(client
        .send_text(&receipt.peer_id, "blocked", "text")
        .is_err());
    issuer.approve_pairing(&matched.session_id).unwrap();
    until(|| {
        issuer.snapshot().peers.iter().any(|p| p.paired)
            && client.snapshot().peers.iter().any(|p| p.paired)
    });
    issuer
        .set_permission(&client.identity.id, "battery", "allow")
        .unwrap();
    issuer.revoke_pairing_invitation(&code.id);
    assert!(issuer
        .snapshot()
        .peers
        .iter()
        .any(|p| p.online && p.paired && p.permissions.share_battery));
    client
        .send_text(&receipt.peer_id, "approved text", "text")
        .unwrap();
    until(|| {
        issuer
            .snapshot()
            .messages
            .iter()
            .any(|m| m.text == "approved text")
    });
}

#[test]
fn wrong_secret_is_not_acknowledged_and_does_not_consume_the_valid_code() {
    let mut fixture = Fixture::new();
    let issuer = fixture.engine("issuer");
    let client = fixture.engine("client");
    let code = create(&issuer);
    let mut wrong = routed(&code.payload, &issuer);
    let first = if wrong.secret.starts_with('0') {
        "1"
    } else {
        "0"
    };
    wrong.secret.replace_range(..1, first);
    assert!(connect(&client, wrong).is_err());
    until(|| lock(&client.state).sessions.is_empty());
    assert!(issuer.snapshot().pairing_requests.is_empty());
    assert!(connect(&client, routed(&code.payload, &issuer)).is_ok());
}

#[test]
fn replacing_or_closing_a_claim_cancels_pending_consent_and_prevents_replay() {
    let mut fixture = Fixture::new();
    let issuer = fixture.engine("issuer");
    let client = fixture.engine("client");
    for replace in [false, true] {
        let code = create(&issuer);
        let receipt = connect(&client, routed(&code.payload, &issuer)).unwrap();
        let session = lock(&issuer.state).sessions[&client.identity.id].clone();
        // The scanner consents on its own; the showing device has not answered yet.
        until(|| session.remote_approved.load(Ordering::SeqCst));
        if replace {
            create(&issuer);
        } else {
            issuer.revoke_pairing_invitation(&code.id);
        }
        assert!(issuer.approve_pairing(&session.id).is_err());
        session.local_approved.store(true, Ordering::SeqCst);
        assert!(issuer
            .complete_pairing(&client.identity.id, &session)
            .is_err());
        until(|| lock(&client.state).sessions.is_empty());
        assert!(connect(&client, routed(&code.payload, &issuer)).is_err());
        assert!(!receipt.paired && lock(&issuer.state).trusted.is_empty());
    }
}

#[test]
fn simultaneous_claims_produce_one_acknowledged_session() {
    let mut fixture = Fixture::new();
    let issuer = fixture.engine("issuer");
    let clients = [fixture.engine("first"), fixture.engine("second")];
    let code = create(&issuer);
    let barrier = Arc::new(std::sync::Barrier::new(2));
    let handles: Vec<_> = clients
        .into_iter()
        .map(|client| {
            let invitation = routed(&code.payload, &issuer);
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                barrier.wait();
                connect(&client, invitation).is_ok()
            })
        })
        .collect();
    assert_eq!(
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .filter(|success| *success)
            .count(),
        1
    );
    assert_eq!(issuer.snapshot().pairing_requests.len(), 1);
    assert!(lock(&issuer.state).trusted.is_empty());
}

#[test]
fn issuer_fingerprint_is_checked_before_sending_hello_or_secret() {
    let mut fixture = Fixture::new();
    let issuer = fixture.engine("issuer");
    let client = fixture.engine("client");
    let code = create(&issuer);
    let mut invitation = Invitation::parse(&code.payload).unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .unwrap();
    let identity = Identity::load(&fixture.root.path().join("wrong-device")).unwrap();
    let (address, server) =
        crate::connect_tests::controlled(&runtime, identity, |mut wire, _| async move {
            assert!(
                protocol::read_frame_skipping_announcements(&mut wire)
                    .await
                    .is_err(),
                "A wrong issuer must receive no application identity or claim"
            );
        });
    invitation.endpoints = vec![address.to_string()];
    assert!(connect(&client, invitation).is_err());
    runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(2), server)
            .await
            .unwrap()
            .unwrap();
    });
    assert!(client.snapshot().pairing_requests.is_empty());
    assert!(lock(&issuer.state).invitation.is_some());
}

#[test]
fn missing_or_mismatched_claim_acknowledgement_never_returns_a_receipt() {
    for mode in 0..3 {
        let mut fixture = Fixture::new();
        let client = fixture.engine("client");
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let identity = Identity::load(&fixture.root.path().join("controlled-issuer")).unwrap();
        let issuer = identity.id.clone();
        let (address, server) =
            crate::connect_tests::controlled(&runtime, identity, move |mut wire, id| async move {
                let Frame::Control(Control::Hello {
                    invitation: Some(claim),
                    ..
                }) = protocol::read_frame_skipping_announcements(&mut wire)
                    .await
                    .unwrap()
                else {
                    panic!("Expected claim")
                };
                protocol::write_frame(
                    &mut wire,
                    Frame::Control(Control::Hello {
                        version: protocol::VERSION,
                        id,
                        name: "Issuer".into(),
                        platform: "test".into(),
                        device_type: "unknown".into(),
                        port: 53317,
                        paired: false,
                        invitation: None,
                        guest: false,
                    }),
                )
                .await
                .unwrap();
                if mode != 0 {
                    let exported = wire
                        .get_ref()
                        .1
                        .export_keying_material([0u8; 32], b"EXPORTER-OneConnect-Pair-v1", None)
                        .unwrap();
                    protocol::write_frame(
                        &mut wire,
                        Frame::Control(Control::InvitationAccepted {
                            id: if mode == 1 { "0".repeat(32) } else { claim.id },
                            session: if mode == 2 {
                                "0".repeat(64)
                            } else {
                                hex::encode(exported)
                            },
                        }),
                    )
                    .await
                    .unwrap();
                }
            });
        let invitation = Invitation {
            issuer,
            id: "b".repeat(32),
            secret: "c".repeat(64),
            endpoints: vec![address.to_string()],
            expires_at: 1,
        };
        assert!(connect(&client, invitation).is_err());
        runtime.block_on(server).unwrap();
        until(|| lock(&client.state).sessions.is_empty());
        assert!(client.snapshot().pairing_requests.is_empty());
        assert!(lock(&client.state).trusted.is_empty());
    }
}
