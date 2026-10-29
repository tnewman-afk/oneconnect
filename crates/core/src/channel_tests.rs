// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use serde_json::json;

fn engine(root: &Path, name: &str, features: &[&str]) -> Arc<Engine> {
    Engine::start(EngineConfig {
        storage_dir: root.join(name).join("state"),
        receive_dir: root.join(name).join("received"),
        name: name.into(),
        bind_address: "127.0.0.1".into(),
        port: 0,
        extra_features: features.iter().map(|f| (*f).to_owned()).collect(),
        ..Default::default()
    })
    .unwrap()
}
fn until(mut predicate: impl FnMut() -> bool) {
    let started = Instant::now();
    while !predicate() {
        assert!(
            started.elapsed() < Duration::from_secs(5),
            "State did not settle"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}
fn pair(a: &Arc<Engine>, b: &Arc<Engine>) -> (String, String) {
    a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))
        .unwrap();
    until(|| a.snapshot().pairing_requests.len() == 1 && b.snapshot().pairing_requests.len() == 1);
    a.approve_pairing(&a.snapshot().pairing_requests[0].id)
        .unwrap();
    b.approve_pairing(&b.snapshot().pairing_requests[0].id)
        .unwrap();
    until(|| {
        [a, b].iter().all(|e| {
            e.snapshot().peers.iter().any(|p| {
                p.paired && p.online && p.capabilities.is_some() && p.grants_from_peer.is_some()
            })
        })
    });
    (a.snapshot().local_device.id, b.snapshot().local_device.id)
}
fn grants(engine: &Engine, of: &str) -> Vec<String> {
    engine
        .snapshot()
        .peers
        .into_iter()
        .find(|p| p.id == of)
        .and_then(|p| p.grants_from_peer)
        .unwrap_or_default()
}
const ALL: [&str; 9] = [
    "volume",
    "calls",
    "notifications",
    "input",
    "commands",
    "folders",
    "photos",
    "clipboard",
    "pen",
];

#[test]
fn shared_state_reaches_only_devices_allowed_to_see_it() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &ALL);
    let pc = engine(root.path(), "PC", &ALL);
    let (phone_id, pc_id) = pair(&phone, &pc);
    let note = json!({ "app": "Chat", "title": "Sam", "text": "Lunch?" });
    phone
        .channel_set("notifications", "n1", Some(note.clone()))
        .unwrap();
    std::thread::sleep(Duration::from_millis(100));
    assert!(pc.snapshot().channels.is_empty());
    // Allowing it sends what is already shared.
    phone
        .set_permission(&pc_id, "notifications", "allow")
        .unwrap();
    until(|| {
        pc.snapshot()
            .channels
            .iter()
            .any(|s| s.peer_id == phone_id && s.key == "n1" && s.body == note)
    });
    phone
        .channel_set("notifications", "n2", Some(json!({})))
        .unwrap();
    phone.channel_set("notifications", "n1", None).unwrap();
    until(|| {
        let keys: Vec<String> = pc.snapshot().channels.into_iter().map(|s| s.key).collect();
        keys == ["n2"]
    });
    // Withdrawing the grant clears it on the PC.
    phone
        .set_permission(&pc_id, "notifications", "block")
        .unwrap();
    until(|| pc.snapshot().channels.is_empty());
    phone.stop();
    pc.stop();
}

#[test]
fn requests_say_whether_this_device_allowed_the_sender() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &ALL);
    let pc = engine(root.path(), "PC", &ALL);
    let (phone_id, pc_id) = pair(&phone, &pc);
    // Nobody allowed input yet: nothing is sent.
    assert!(phone
        .channel_send(&pc_id, "input", "move", json!({ "dx": 3 }))
        .is_err());
    pc.set_permission(&phone_id, "input", "allow").unwrap();
    until(|| grants(&phone, &pc_id).iter().any(|g| g == "input"));
    phone
        .channel_send(&pc_id, "input", "move", json!({ "dx": 3 }))
        .unwrap();
    let mut got = vec![];
    until(|| {
        got.extend(pc.take_channel_messages());
        !got.is_empty()
    });
    assert_eq!(got[0].peer_id, phone_id);
    assert_eq!(got[0].body, json!({ "dx": 3 }));
    assert!(got[0].granted);
    assert!(pc.channel_allowed(&phone_id, "input"));
    // The PC may answer over a channel the phone owns; the phone sees it
    // wasn't something it allowed the PC to do.
    pc.channel_send(&phone_id, "input", "ok", json!(null))
        .unwrap();
    let mut back = vec![];
    until(|| {
        back.extend(phone.take_channel_messages());
        !back.is_empty()
    });
    assert!(!back[0].granted);
    phone.stop();
    pc.stop();
}

#[test]
fn older_builds_never_receive_channel_messages() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &ALL);
    let old = engine(root.path(), "Old", &[]);
    let (_, old_id) = pair(&phone, &old);
    phone.set_permission(&old_id, "media", "allow").unwrap();
    phone
        .channel_set("volume", "level", Some(json!(40)))
        .unwrap();
    let error = phone
        .channel_send(&old_id, "volume", "set", json!(50))
        .unwrap_err();
    assert!(error.to_string().contains("Update OneConnect"));
    // A grant that needs a channel can't be asked of it either.
    assert!(phone.request_grant(&old_id, "input").is_err());
    std::thread::sleep(Duration::from_millis(100));
    assert!(old.snapshot().channels.is_empty());
    phone.stop();
    old.stop();
}

#[test]
fn bad_channel_data_is_refused_locally() {
    let root = tempfile::tempdir().unwrap();
    let phone = engine(root.path(), "Phone", &ALL);
    assert!(phone.channel_set("shell", "x", Some(json!(1))).is_err());
    assert!(phone.channel_set("volume", "", Some(json!(1))).is_err());
    let big = "x".repeat(MAX_BODY);
    assert!(phone.channel_set("photos", "p", Some(json!(big))).is_err());
    phone.stop();
}
