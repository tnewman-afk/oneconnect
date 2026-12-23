// SPDX-License-Identifier: GPL-3.0-only
//! Private Android JNI boundary. The service is the sole owner of the engine.
//! JSON carries small control messages; file bytes stay in bounded Rust streams.
use anyhow::{anyhow, bail, Context, Result};
use jni::{
    objects::{JByteArray, JObject, JString},
    sys::{jobjectArray, jstring},
    JNIEnv,
};
use oneconnect_core::{create_identity, BatteryStatus, Engine, EngineConfig, Snapshot};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};

static ENGINE: OnceLock<Mutex<Option<Arc<Engine>>>> = OnceLock::new();

fn string<'a>(request: &'a Value, key: &str) -> Result<&'a str> {
    request[key]
        .as_str()
        .with_context(|| format!("Missing {key}"))
}

fn battery_status(request: &Value) -> Result<Option<BatteryStatus>> {
    serde_json::from_value(
        request
            .get("status")
            .context("Missing battery status")?
            .clone(),
    )
    .context("Invalid battery status")
}

/// A channel body: JSON, or from the app's string commands, JSON text.
fn body(request: &Value) -> Result<Value> {
    match &request["body"] {
        Value::String(text) => serde_json::from_str(text).context("Invalid channel body"),
        value => Ok(value.clone()),
    }
}

fn group_members(request: &Value) -> Result<Vec<String>> {
    request["members"]
        .as_array()
        .context("Missing members")?
        .iter()
        .map(|m| m.as_str().map(str::to_owned).context("Invalid member"))
        .collect()
}

/// What only some phones can do: lock the screen or open a link while another
/// app is in front, which Android allows with the person's Shizuku helper.
fn optional_features(request: &Value) -> Vec<String> {
    request["features"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|f| ["lock", "open"].contains(f))
        .map(str::to_owned)
        .collect()
}

fn dispatch(
    engine: &mut Option<Arc<Engine>>,
    request: &Value,
    identity: Option<(Vec<u8>, Vec<u8>)>,
) -> Result<Value> {
    let action = string(request, "action")?;
    if action == "start" {
        if let Some(engine) = engine.as_ref() {
            return Ok(serde_json::to_value(engine.snapshot())?);
        }
        let port = request["port"]
            .as_u64()
            .unwrap_or(oneconnect_core::DEFAULT_PORT.into());
        let config = EngineConfig {
            storage_dir: PathBuf::from(string(request, "storageDir")?),
            receive_dir: PathBuf::from(string(request, "receiveDir")?),
            name: string(request, "name")?.to_owned(),
            platform: "android".into(),
            device_type: request["deviceType"].as_str().unwrap_or("phone").to_owned(),
            port: u16::try_from(port).context("Invalid port")?,
            // Instrumented tests pass an exact port; the app may fall back.
            port_attempts: request["portAttempts"]
                .as_u64()
                .and_then(|v| u16::try_from(v).ok())
                .unwrap_or(1),
            bind_address: string(request, "bindAddress")?.to_owned(),
            // Android shares its battery; media and clipboard stay app-driven.
            extra_features: [
                // Received folders save into Downloads with their structure.
                "files.folders",
                "battery.share",
                "ring",
                "status.share",
                // Channels this app understands, and what this phone shares over them.
                "volume",
                "calls",
                "notifications",
                "input",
                "commands",
                "folders",
                "photos",
                "clipboard",
                // This phone or tablet can be a PC's drawing tablet.
                "pen",
                "notifications.share",
                "photos.share",
                "calls.share",
                // Shared notifications describe calls and conversations, and a ringing call can be silenced.
                "notifications.calls",
                // PCs this phone allows may type here through the OneConnect keyboard.
                "input.share",
                // ...and, with remote control turned on, navigate, use media keys and a pointer.
                "input.remote",
            ]
            .map(String::from)
            .to_vec(),
        };
        let (certificate, key) =
            identity.context("Device identity must be unlocked by Android Keystore")?;
        let started = Engine::start_with_identity(config, certificate, key)?;
        let snapshot = serde_json::to_value(started.snapshot())?;
        *engine = Some(started);
        return Ok(snapshot);
    }
    if action == "stop" {
        if let Some(engine) = engine.take() {
            // "paused" when the person pauses connections, so devices say so.
            engine.stop_with_reason(request["reason"].as_str().unwrap_or("quit"));
        }
        *lock_delivered() = None;
        return Ok(Value::Null);
    }
    let engine = engine
        .as_ref()
        .context("Connections are stopped. Tap Connect to start.")?;
    match action {
        "snapshot" => Ok(serde_json::to_value(engine.snapshot())?),
        "updateBattery" => {
            engine.update_local_battery(battery_status(request)?)?;
            Ok(Value::Null)
        }
        "updateMedia" => {
            engine.update_local_media(
                serde_json::from_value(request["status"].clone())
                    .context("Invalid media status")?,
            )?;
            Ok(Value::Null)
        }
        "finishMediaCommand" => {
            let command: oneconnect_core::MediaCommand =
                serde_json::from_value(request["command"].clone())
                    .context("Invalid media command")?;
            engine.finish_media_command(&command, request["error"].as_str().map(str::to_owned));
            Ok(Value::Null)
        }
        "channelSet" => {
            engine.channel_set(
                string(request, "channel")?,
                string(request, "key")?,
                Some(body(request)?).filter(|b| !b.is_null()),
            )?;
            Ok(Value::Null)
        }
        "channelSend" => {
            engine.channel_send(
                string(request, "peerId")?,
                string(request, "channel")?,
                string(request, "key")?,
                body(request)?,
            )?;
            Ok(Value::Null)
        }
        "updateStatus" => {
            engine.update_local_status(Some(
                serde_json::from_value(request["status"].clone())
                    .context("Invalid phone status")?,
            ))?;
            Ok(Value::Null)
        }
        "connect" => Ok(serde_json::to_value(
            engine.connect_with_receipt(string(request, "address")?)?,
        )?),
        "connectInvitation" => Ok(serde_json::to_value(
            engine.connect_pairing_invitation(string(request, "payload")?)?,
        )?),
        "approvePairing" => {
            engine.approve_pairing(string(request, "requestId")?)?;
            Ok(Value::Null)
        }
        "rejectPairing" => {
            engine.reject_pairing(string(request, "requestId")?)?;
            Ok(Value::Null)
        }
        "unpair" => {
            engine.unpair(string(request, "peerId")?)?;
            Ok(Value::Null)
        }
        "setPermission" => {
            engine.set_permission(
                string(request, "peerId")?,
                string(request, "permission")?,
                string(request, "value")?,
            )?;
            Ok(Value::Null)
        }
        "rename" => {
            engine.rename_local(string(request, "name")?)?;
            Ok(Value::Null)
        }
        "openGuestWindow" => {
            engine.open_guest_window()?;
            Ok(Value::Null)
        }
        "closeGuestWindow" => {
            engine.close_guest_window();
            Ok(Value::Null)
        }
        "createGroup" => Ok(json!(
            engine.create_group(string(request, "name")?, &group_members(request)?)?
        )),
        "renameGroup" => {
            engine.rename_group(string(request, "groupId")?, string(request, "name")?)?;
            Ok(Value::Null)
        }
        "setGroupMembers" => {
            engine.set_group_members(string(request, "groupId")?, &group_members(request)?)?;
            Ok(Value::Null)
        }
        "deleteGroup" => {
            engine.delete_group(string(request, "groupId")?)?;
            Ok(Value::Null)
        }
        "addToMyDevices" => {
            engine.add_to_my_devices(string(request, "peerId")?)?;
            Ok(Value::Null)
        }
        "sendTextToGroup" => Ok(serde_json::to_value(engine.send_text_to_group(
            string(request, "groupId")?,
            string(request, "text")?,
            request["kind"].as_str().unwrap_or("text"),
        )?)?),
        "sendText" => Ok(json!(engine.send_text(
            string(request, "peerId")?,
            string(request, "text")?,
            request["kind"].as_str().unwrap_or("text")
        )?)),
        "requestAction" => {
            engine.request_action(
                string(request, "peerId")?,
                string(request, "kind")?,
                // Commands from the app arrive as strings.
                request["active"]
                    .as_bool()
                    .or_else(|| request["active"].as_str().map(|v| v == "true"))
                    .unwrap_or(true),
            )?;
            Ok(Value::Null)
        }
        "openOnDevice" => Ok(Value::String(
            engine.open_on_device(string(request, "peerId")?, string(request, "url")?)?,
        )),
        "stopAction" => {
            engine.stop_action(string(request, "peerId")?, string(request, "kind")?);
            Ok(Value::Null)
        }
        "setFeatures" => {
            engine.set_optional_features(optional_features(request));
            Ok(Value::Null)
        }
        // The app locked the screen or opened a link for a device, or couldn't.
        "finishAction" => {
            let (peer, error) = (
                string(request, "peerId")?,
                request["error"].as_str().map(str::to_owned),
            );
            match string(request, "kind")? {
                "lock" => engine.finish_lock(peer, error),
                "open" => engine.finish_open(peer, error),
                _ => bail!("Unknown action"),
            }
            Ok(Value::Null)
        }
        "mediaCommand" => {
            engine.send_media_command(
                string(request, "peerId")?,
                string(request, "sessionId")?,
                string(request, "command")?,
                request["positionMs"].as_str().unwrap_or("0").parse()?,
            )?;
            Ok(Value::Null)
        }
        "publishFile" => Ok(json!(
            engine.add_shared_file(&PathBuf::from(string(request, "path")?))?
        )),
        "removeSharedFile" => {
            engine.remove_shared_file(string(request, "itemId")?)?;
            Ok(Value::Null)
        }
        "browseLibrary" => {
            engine.browse_library(
                string(request, "peerId")?,
                request["offset"].as_str().unwrap_or("0").parse()?,
            )?;
            Ok(Value::Null)
        }
        "downloadSharedFile" => {
            engine.download_shared_file(string(request, "peerId")?, string(request, "itemId")?)?;
            Ok(Value::Null)
        }
        "pendingSendSources" => Ok(json!(engine.pending_send_sources())),
        "sendFile" => Ok(json!(engine.send_file(
            string(request, "peerId")?,
            &PathBuf::from(string(request, "path")?)
        )?)),
        "sendFolder" => Ok(json!(engine.send_folder(
            string(request, "peerId")?,
            &PathBuf::from(string(request, "path")?)
        )?)),
        "sendAsGuest" => Ok(json!(engine.send_as_guest(
            string(request, "address")?,
            &PathBuf::from(string(request, "path")?)
        )?)),
        "cancelTransfer" => {
            engine.cancel_transfer(string(request, "transferId")?)?;
            Ok(Value::Null)
        }
        "requestGrant" => {
            engine.request_grant(string(request, "peerId")?, string(request, "feature")?)?;
            Ok(Value::Null)
        }
        "dismissGrantRequest" => {
            engine.dismiss_grant_request(string(request, "requestId")?)?;
            Ok(Value::Null)
        }
        "markOpened" => {
            engine.mark_opened(string(request, "messageId")?)?;
            Ok(Value::Null)
        }
        "setHistoryRetention" => {
            engine.set_history_retention(string(request, "days")?.parse()?)?;
            Ok(Value::Null)
        }
        // The webview-free UI still gets only drawing modules and an ID.
        "createInvitation" => {
            let endpoints = string(request, "endpoints")?
                .split(',')
                .filter(|e| !e.is_empty())
                .map(str::to_owned)
                .collect();
            let code = engine.create_pairing_invitation(endpoints)?;
            Ok(
                json!({"id": code.id, "modules": code.modules, "expiresInSeconds": code.expires_in_seconds}),
            )
        }
        "revokeInvitation" => {
            engine.revoke_pairing_invitation(string(request, "invitationId")?);
            Ok(Value::Null)
        }
        "answerFileOffer" => {
            engine.answer_file_offer(
                string(request, "offerId")?,
                string(request, "accept")? == "true",
            )?;
            Ok(Value::Null)
        }
        "clearHistory" => {
            engine.clear_history()?;
            Ok(Value::Null)
        }
        "testConnection" => {
            engine.test_connection(string(request, "peerId")?)?;
            Ok(Value::Null)
        }
        "networkChanged" => {
            engine.network_changed();
            Ok(Value::Null)
        }
        "setDualLinks" => {
            engine.set_dual_links(request["on"].as_bool().unwrap_or(true));
            Ok(Value::Null)
        }
        // A Bluetooth connection the app accepted: a one-time loopback port and token to hand it over.
        "bluetoothBridge" => {
            let attempt = request["attempt"].as_str().map(str::parse).transpose()?;
            let (port, token) = engine
                .bluetooth_bridge_attempt(request["dialed"].as_bool().unwrap_or(false), attempt)?;
            Ok(json!({ "port": port, "token": token }))
        }
        _ => bail!("Unknown action"),
    }
}

fn transact_with_identity(request: &str, identity: Option<(Vec<u8>, Vec<u8>)>) -> String {
    let result = (|| -> Result<Value> {
        if request.len() > 128 * 1024 {
            bail!("Request is too large")
        }
        let request: Value = serde_json::from_str(request).context("Invalid request")?;
        let mut engine = ENGINE
            .get_or_init(|| Mutex::new(None))
            .lock()
            .map_err(|_| anyhow!("Connection service needs to restart"))?;
        dispatch(&mut engine, &request, identity)
    })();
    match result {
        Ok(value) => json!({"result": value}).to_string(),
        Err(error) => json!({"error": error.to_string()}).to_string(),
    }
}
fn transact(request: &str) -> String {
    transact_with_identity(request, None)
}

/// The state last handed to the Kotlin event pump, to diff the next batch from.
static DELIVERED: OnceLock<Mutex<Option<(u64, Snapshot)>>> = OnceLock::new();
fn lock_delivered() -> std::sync::MutexGuard<'static, Option<(u64, Snapshot)>> {
    DELIVERED
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
}
/// Block until state is newer than `since` or the timeout passes. Returns
/// typed events from `since`, or a full snapshot when the caller is behind.
/// The engine lock is not held while waiting, so other calls proceed.
fn await_events(since: i64, timeout_ms: i64) -> Result<Value> {
    let engine = ENGINE
        .get_or_init(|| Mutex::new(None))
        .lock()
        .map_err(|_| anyhow!("Connection service needs to restart"))?
        .clone()
        .context("Connections are stopped.")?;
    let since = u64::try_from(since).unwrap_or(0);
    let timeout = std::time::Duration::from_millis(u64::try_from(timeout_ms.clamp(0, 60_000))?);
    engine.wait_for_change(since, timeout);
    let (revision, snapshot) = engine.snapshot_with_revision();
    let mut delivered = lock_delivered();
    let mut response = match delivered.as_ref() {
        Some((base, previous)) if *base == since && revision >= since => {
            json!({"base": since, "revision": revision, "events": oneconnect_core::events::diff(previous, &snapshot)})
        }
        _ => json!({"revision": revision, "snapshot": snapshot}),
    };
    // Channel requests ride along with the batch that woke for them.
    let messages = engine.take_channel_messages();
    if !messages.is_empty() {
        response["messages"] = serde_json::to_value(messages)?;
    }
    // Playback commands from a device this phone lets control its media.
    let commands: Vec<_> = engine
        .take_media_commands()
        .into_iter()
        .filter(|c| engine.media_command_allowed(c))
        .collect();
    if !commands.is_empty() {
        response["mediaCommands"] = serde_json::to_value(commands)?;
    }
    // Single requests to lock this phone or open a link, still allowed now.
    let locks: Vec<_> = engine
        .take_lock_requests()
        .into_iter()
        .filter(|peer| engine.action_allowed(peer, "lock"))
        .collect();
    if !locks.is_empty() {
        response["lockRequests"] = json!(locks);
    }
    let links: Vec<_> = engine
        .take_open_requests()
        .into_iter()
        .filter(|(peer, _)| engine.action_allowed(peer, "open"))
        .map(|(peer, url)| json!({"peerId": peer, "url": url}))
        .collect();
    if !links.is_empty() {
        response["openRequests"] = json!(links);
    }
    *delivered = Some((revision, snapshot));
    Ok(response)
}

#[no_mangle]
pub extern "system" fn Java_app_oneconnect_android_NativeBridge_awaitEvents(
    env: JNIEnv,
    _: JObject,
    since: jni::sys::jlong,
    timeout_ms: jni::sys::jlong,
) -> jstring {
    let response = std::panic::catch_unwind(|| match await_events(since, timeout_ms) {
        Ok(value) => json!({"result": value}).to_string(),
        Err(error) => json!({"error": error.to_string()}).to_string(),
    })
    .unwrap_or_else(|_| json!({"error": "Connection service needs to restart"}).to_string());
    match env.new_string(response) {
        Ok(value) => value.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[no_mangle]
pub extern "system" fn Java_app_oneconnect_android_NativeBridge_generateIdentity(
    mut env: JNIEnv,
    _: JObject,
) -> jobjectArray {
    let result = (|| -> Result<jobjectArray> {
        let identity = create_identity()?;
        let array = env.new_object_array(2, "[B", JObject::null())?;
        let certificate = env.byte_array_from_slice(&identity.certificate_der)?;
        let key = env.byte_array_from_slice(&identity.private_key_pkcs8)?;
        env.set_object_array_element(&array, 0, certificate)?;
        env.set_object_array_element(&array, 1, key)?;
        Ok(array.into_raw())
    })();
    match result {
        Ok(value) => value,
        Err(_) => {
            let _ = env.throw_new(
                "java/lang/IllegalStateException",
                "Could not create device identity",
            );
            std::ptr::null_mut()
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_app_oneconnect_android_NativeBridge_startWithIdentity(
    mut env: JNIEnv,
    _: JObject,
    request: JString,
    certificate: JByteArray,
    key: JByteArray,
) -> jstring {
    let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<String> {
        let request = String::from(env.get_string(&request)?);
        let certificate = env.convert_byte_array(&certificate)?;
        let key = env.convert_byte_array(&key)?;
        Ok(transact_with_identity(&request, Some((certificate, key))))
    }))
    .ok()
    .and_then(Result::ok)
    .unwrap_or_else(|| json!({"error":"Could not unlock device identity"}).to_string());
    env.new_string(response)
        .map(|value| value.into_raw())
        .unwrap_or(std::ptr::null_mut())
}

/// Never unwind across the JNI boundary; errors return a small structured result.
#[no_mangle]
pub extern "system" fn Java_app_oneconnect_android_NativeBridge_transact(
    mut env: JNIEnv,
    _: JObject,
    request: JString,
) -> jstring {
    let response = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        match env.get_string(&request) {
            Ok(value) => transact(&String::from(value)),
            Err(_) => json!({"error": "Could not read request"}).to_string(),
        }
    }))
    .unwrap_or_else(|_| json!({"error": "Connection service needs to restart"}).to_string());
    match env.new_string(response) {
        Ok(value) => value.into_raw(),
        Err(_) => std::ptr::null_mut(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn battery_provider_requires_an_explicit_well_typed_reading_or_withdrawal() {
        assert_eq!(battery_status(&json!({"status":null})).unwrap(), None);
        assert_eq!(
            battery_status(&json!({"status":{"level":0,"charging":false}})).unwrap(),
            Some(BatteryStatus {
                level: 0,
                charging: false
            })
        );
        for request in [
            json!({}),
            json!({"status":{}}),
            json!({"status":{"level":-1,"charging":false}}),
            json!({"status":{"level":256,"charging":false}}),
            json!({"status":{"level":50,"charging":"false"}}),
            json!({"status":{"level":50,"charging":false,"extra":"ignored"}}),
        ] {
            assert!(battery_status(&request).is_err());
        }
    }
    #[test]
    fn malformed_or_oversized_requests_stay_inside_boundary() {
        assert!(serde_json::from_str::<Value>(&transact("not json")).unwrap()["error"].is_string());
        assert!(
            serde_json::from_str::<Value>(&transact(&"x".repeat(129 * 1024))).unwrap()["error"]
                .is_string()
        );
    }
    #[test]
    fn only_known_optional_features_can_be_turned_on_by_the_app() {
        assert_eq!(
            optional_features(&json!({"features":["lock","open","awake","commands",7]})),
            ["lock", "open"]
        );
        assert!(optional_features(&json!({})).is_empty());
        assert!(optional_features(&json!({"features":"lock"})).is_empty());
    }
    #[test]
    fn stopped_engine_cannot_dispatch_privileged_actions() {
        let mut engine = None;
        let error = dispatch(
            &mut engine,
            &json!({"action":"sendText","peerId":"missing","text":"secret"}),
            None,
        )
        .unwrap_err();
        assert!(error.to_string().contains("stopped"));
        assert!(dispatch(&mut engine, &json!({"action":"stop"}), None).is_ok());
    }
    #[test]
    fn permission_action_validates_and_returns_the_persisted_snapshot() {
        let root = tempfile::tempdir().unwrap();
        let local = Engine::start(EngineConfig {
            storage_dir: root.path().join("local-state"),
            receive_dir: root.path().join("local-received"),
            bind_address: "127.0.0.1".into(),
            ..Default::default()
        })
        .unwrap();
        let peer = Engine::start(EngineConfig {
            storage_dir: root.path().join("peer-state"),
            receive_dir: root.path().join("peer-received"),
            bind_address: "127.0.0.1".into(),
            ..Default::default()
        })
        .unwrap();
        let mut owner = Some(local.clone());
        let result = dispatch(
            &mut owner,
            &json!({"action":"connect","address":format!("127.0.0.1:{}", peer.snapshot().local_device.port)}),
            None,
        ).unwrap();
        let receipt: oneconnect_core::ConnectReceipt = serde_json::from_value(result).unwrap();
        assert_eq!(receipt.peer_id, peer.snapshot().local_device.id);
        assert_eq!(
            receipt.pairing_request_id.as_deref(),
            Some(receipt.session_id.as_str())
        );
        assert!(!receipt.paired);
        assert!(local
            .snapshot()
            .pairing_requests
            .iter()
            .any(|request| request.id == receipt.session_id && request.peer_id == receipt.peer_id));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while local.snapshot().pairing_requests.is_empty()
            || peer.snapshot().pairing_requests.is_empty()
        {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        local
            .approve_pairing(&local.snapshot().pairing_requests[0].id)
            .unwrap();
        peer.approve_pairing(&peer.snapshot().pairing_requests[0].id)
            .unwrap();
        while local.snapshot().peers.iter().all(|p| !p.paired) {
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let peer_id = peer.snapshot().local_device.id;
        dispatch(&mut owner,&json!({"action":"setPermission","peerId":peer_id,"permission":"files","value":"block"}),None).unwrap();
        let snapshot = dispatch(&mut owner, &json!({"action":"snapshot"}), None).unwrap();
        assert_eq!(snapshot["peers"][0]["permissions"]["receiveFiles"], false);
        assert_eq!(snapshot["peers"][0]["permissions"]["receiveText"], true);
        assert!(dispatch(
            &mut owner,
            &json!({"action":"setPermission","peerId":peer_id,"permission":"files","value":"deny"}),
            None
        )
        .is_err());
        dispatch(&mut owner, &json!({"action":"stop"}), None).unwrap();
        peer.stop();
    }
}
