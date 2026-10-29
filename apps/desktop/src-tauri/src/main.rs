// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod addresses;
mod batch;
mod host;
#[cfg(windows)]
mod memory;
mod notify;
#[rustfmt::skip]
mod strings;
mod subscriptions;

use oneconnect_daemon::{Client, Pool};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    process::{Command, Stdio},
    sync::Arc,
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::{ipc::Channel, Emitter, Manager, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

struct ServiceState {
    storage: PathBuf,
    pool: Arc<Pool>,
    receive: PathBuf,
    binary: PathBuf,
    last_launch: Mutex<Option<Instant>>,
    last_picker_directory: Mutex<Option<PathBuf>>,
}
struct ClipboardState(Mutex<Option<arboard::Clipboard>>);
struct BatchState(std::sync::Arc<batch::Queue>);
struct BatchBackend {
    pool: Arc<Pool>,
}
impl BatchBackend {
    fn request(&self, request: Value) -> Result<Value, String> {
        let response = self
            .pool
            .request(request)
            .map_err(|_| "Couldn’t reach the connection service.".to_owned())?;
        if response["ok"] != true {
            return Err(response["error"]
                .as_str()
                .unwrap_or("That request didn’t finish. Try again.")
                .to_owned());
        }
        Ok(response)
    }
}
impl batch::Backend for BatchBackend {
    fn snapshot(&self) -> Result<Value, String> {
        self.request(json!({"action":"snapshot"}))
    }
    fn send(&self, peer: &str, path: &std::path::Path) -> Result<String, batch::SendError> {
        let action = if path.is_dir() {
            "send_folder"
        } else {
            "send_file"
        };
        let response = self
            .pool
            .request(json!({"action":action,"peerId":peer,"path":path}))
            .map_err(|_| {
                batch::SendError::Uncertain(
                "Couldn’t confirm this file’s result. Check the receiving device before retrying."
                    .into(),
            )
            })?;
        if response["ok"] != true {
            return Err(batch::SendError::Rejected(
                response["error"]
                    .as_str()
                    .unwrap_or("This file couldn’t start.")
                    .to_owned(),
            ));
        }
        response["result"].as_str().map(str::to_owned).ok_or_else(|| batch::SendError::Uncertain("The connection service didn’t confirm this transfer. Check the receiving device before retrying.".into()))
    }
    fn cancel(&self, transfer: &str) -> Result<(), String> {
        self.request(json!({"action":"cancel_transfer","transferId":transfer}))
            .map(|_| ())
    }
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum FeaturePermission {
    Files,
    Text,
    Battery,
    Clipboard,
    Library,
    Media,
    Ring,
    Lock,
    Awake,
    Open,
    Status,
    Notifications,
    Input,
    Commands,
    Photos,
    /// Local only: lock this PC when the device leaves, pause media here
    /// during its calls, receive its new screenshots.
    Proximity,
    Calls,
    Screenshots,
    /// Local only: tell me when its battery is low.
    #[serde(rename = "batteryAlert")]
    BatteryAlert,
    /// Local only: pause notifications here while it is in Do Not Disturb.
    #[serde(rename = "followFocus")]
    FollowFocus,
    /// Local only: its notifications pop up here only while this PC is in use.
    #[serde(rename = "notesWhenActive")]
    NotesWhenActive,
}

/// Channels the interface may send on; see crates/core/src/channel.rs.
#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum ChannelName {
    Volume,
    Input,
    Notifications,
    Commands,
    Folders,
    Photos,
}

/// Ring, Lock and Keep awake on another device.
#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum DeviceActionKind {
    Ring,
    Lock,
    Awake,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum PermissionDecision {
    Allow,
    Block,
    /// Files only: ask before each file.
    Ask,
}

/// An explicit allowlist keeps arbitrary daemon operations and filesystem paths
/// out of the webview command surface. File paths come only from the native picker.
#[derive(Deserialize, serde::Serialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum ServiceAction {
    Connect {
        address: String,
    },
    ApprovePairing {
        #[serde(rename = "requestId")]
        request_id: String,
    },
    RejectPairing {
        #[serde(rename = "requestId")]
        request_id: String,
    },
    Unpair {
        #[serde(rename = "peerId")]
        peer_id: String,
    },
    SetPermission {
        #[serde(rename = "peerId")]
        peer_id: String,
        permission: FeaturePermission,
        value: PermissionDecision,
    },
    SendText {
        #[serde(rename = "peerId")]
        peer_id: String,
        text: String,
        kind: String,
    },
    CreateGroup {
        name: String,
        members: Vec<String>,
    },
    OpenGuestWindow,
    /// Add device › Over Bluetooth: system-paired devices, and connecting to one.
    BluetoothDevices,
    BluetoothConnect {
        address: String,
    },
    CloseGuestWindow,
    RenameGroup {
        #[serde(rename = "groupId")]
        group_id: String,
        name: String,
    },
    SetGroupMembers {
        #[serde(rename = "groupId")]
        group_id: String,
        members: Vec<String>,
    },
    DeleteGroup {
        #[serde(rename = "groupId")]
        group_id: String,
    },
    AddToMyDevices {
        #[serde(rename = "peerId")]
        peer_id: String,
    },
    SendTextToGroup {
        #[serde(rename = "groupId")]
        group_id: String,
        text: String,
        kind: String,
    },
    CancelTransfer {
        #[serde(rename = "transferId")]
        transfer_id: String,
    },
    BrowseLibrary {
        #[serde(rename = "peerId")]
        peer_id: String,
        offset: u32,
    },
    DownloadSharedFile {
        #[serde(rename = "peerId")]
        peer_id: String,
        #[serde(rename = "itemId")]
        item_id: String,
    },
    RemoveSharedFile {
        #[serde(rename = "itemId")]
        item_id: String,
    },
    MediaCommand {
        #[serde(rename = "peerId")]
        peer_id: String,
        #[serde(rename = "sessionId")]
        session_id: String,
        command: String,
        #[serde(rename = "positionMs")]
        position_ms: u64,
    },
    RenameLocal {
        name: String,
    },
    Revision,
    RequestGrant {
        #[serde(rename = "peerId")]
        peer_id: String,
        feature: FeaturePermission,
    },
    DismissGrantRequest {
        #[serde(rename = "requestId")]
        request_id: String,
    },
    MarkOpened {
        #[serde(rename = "messageId")]
        message_id: String,
    },
    TestConnection {
        #[serde(rename = "peerId")]
        peer_id: String,
    },
    SetHistoryRetention {
        days: u32,
    },
    ClearHistory,
    AnswerFileOffer {
        #[serde(rename = "offerId")]
        offer_id: String,
        accept: bool,
    },
    RequestAction {
        #[serde(rename = "peerId")]
        peer_id: String,
        kind: DeviceActionKind,
        active: bool,
    },
    StopAction {
        #[serde(rename = "peerId")]
        peer_id: String,
        kind: DeviceActionKind,
    },
    OpenOnDevice {
        #[serde(rename = "peerId")]
        peer_id: String,
        url: String,
    },
    ChannelSend {
        #[serde(rename = "peerId")]
        peer_id: String,
        channel: ChannelName,
        key: String,
        body: serde_json::Value,
    },
}
impl ServiceAction {
    /// The window may type on another device (text and named keys) but never
    /// move its pointer or click: those stay with the device's own touchpad.
    fn allowed(&self) -> bool {
        !matches!(self, ServiceAction::ChannelSend { channel: ChannelName::Input, key, .. } if key != "text" && key != "key")
    }
}

fn launch_service(state: &ServiceState) -> Result<(), String> {
    let mut last = state
        .last_launch
        .lock()
        .map_err(|_| "Please restart OneConnect.")?;
    if last.is_some_and(|time| time.elapsed() < Duration::from_secs(10)) {
        return Ok(());
    }
    if !state.binary.is_file() {
        return Err("The connection service is missing. Reinstall OneConnect, or run the native development build.".into());
    }
    let mut command = Command::new(&state.binary);
    command
        .arg("--storage-dir")
        .arg(&state.storage)
        .arg("--receive-dir")
        .arg(&state.receive)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000 | 0x00000200); // CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP
    }
    let mut child = command.spawn().map_err(|_| {
        "Couldn’t start the connection service. Please restart OneConnect.".to_owned()
    })?;
    // Reap the child without coupling the daemon's lifetime to the UI.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    *last = Some(Instant::now());
    Ok(())
}

#[tauri::command]
async fn connection_addresses() -> Result<Vec<String>, String> {
    tauri::async_runtime::spawn_blocking(addresses::read)
        .await
        .map_err(|_| "Couldn’t read this computer’s network addresses. Try Refresh.".to_owned())?
}

#[tauri::command]
async fn create_pairing_code(app: tauri::AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let pool = &app.state::<ServiceState>().pool;
        let current = pool.request(json!({"action":"snapshot"})).map_err(|_| "Couldn’t reach the connection service.")?;
        let port = current["snapshot"]["localDevice"]["port"].as_u64()
            .filter(|port| (1..=65535).contains(port)).ok_or("The connection service is not ready.")?;
        let endpoints: Vec<_> = addresses::read()?.into_iter().take(4).map(|host| format!("{host}:{port}")).collect();
        if endpoints.is_empty() { return Err("Connect this computer to a network, then try again.".into()); }
        let response = pool.request(json!({"action":"create_invitation","endpoints":endpoints})).map_err(|_| "Couldn’t create a pairing code.")?;
        if response["ok"] != true { return Err(response["error"].as_str().unwrap_or("Couldn’t create a pairing code.").to_owned()); }
        let code = &response["invitation"];
        // The raw URL/token stays native; the webview receives only drawing
        // modules, an opaque ID and an advisory countdown.
        Ok(json!({"id":code["id"],"modules":code["modules"],"expiresInSeconds":code["expiresInSeconds"]}))
    }).await.map_err(|_| "Couldn’t create a pairing code.".to_owned())?
}

#[tauri::command]
async fn revoke_pairing_code(app: tauri::AppHandle, invitation_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let response = app
            .state::<ServiceState>()
            .pool
            .request(json!({"action":"revoke_invitation","invitationId":invitation_id}))
            .map_err(|_| "Couldn’t close this pairing code.".to_owned())?;
        if response["ok"] != true {
            return Err("Couldn’t close this pairing code.".into());
        }
        Ok(())
    })
    .await
    .map_err(|_| "Couldn’t close this pairing code.".to_owned())?
}

#[tauri::command]
async fn service_snapshot(app: tauri::AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<ServiceState>();
        if let Ok(response) = state.pool.request(json!({ "action": "snapshot" })) {
            return Ok(response);
        }
        launch_service(&state)?;
        for _ in 0..40 {
            std::thread::sleep(Duration::from_millis(125));
            if let Ok(response) = state.pool.request(json!({ "action": "snapshot" })) {
                return Ok(response);
            }
        }
        Err("The connection service hasn’t responded yet. Try again, or restart OneConnect.".into())
    })
    .await
    .map_err(|_| "Couldn’t reach the connection service.".to_owned())?
}

/// Stream engine state to the webview: a snapshot, then event batches. If the
/// service is missing it is started; if it stops, the stream resumes with a
/// fresh snapshot. Replaced on reload and cancelled on cleanup or window close.
#[tauri::command]
fn subscribe_service(app: tauri::AppHandle, subscription_id: String, channel: Channel<Value>) {
    let handle = app.clone();
    app.state::<subscriptions::Subscriptions>()
        .replace(subscription_id, move || {
            tauri::async_runtime::spawn(async move {
                let app = handle;
                let storage = app.state::<ServiceState>().storage.clone();
                let mut open = true;
                let mut delay = Duration::from_millis(250);
                while open {
                    let mut delivered = false;
                    let result = Client::subscribe_async(&storage, |frame| {
                        delivered = true;
                        open = channel.send(frame).is_ok();
                        open
                    })
                    .await;
                    if !open {
                        break;
                    }
                    if delivered {
                        delay = Duration::from_millis(250);
                    }
                    let error = match result {
                        Ok(()) => "The connection service stopped.".to_owned(),
                        Err(_) => {
                            let _ = launch_service(&app.state::<ServiceState>());
                            "The connection service hasn’t responded yet.".to_owned()
                        }
                    };
                    open = channel
                        .send(json!({"type":"unavailable","error":error}))
                        .is_ok();
                    tokio::time::sleep(delay).await;
                    delay = (delay * 2).min(Duration::from_secs(5));
                }
            })
        });
}

#[tauri::command]
fn unsubscribe_service(state: State<'_, subscriptions::Subscriptions>, subscription_id: String) {
    state.stop(Some(&subscription_id));
}

#[tauri::command]
async fn service_action(
    state: State<'_, ServiceState>,
    request: ServiceAction,
) -> Result<Value, String> {
    if !request.allowed() {
        return Err("That request isn’t available here.".into());
    }
    let pool = state.pool.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let value =
            serde_json::to_value(request).map_err(|_| "Couldn’t read that request.".to_owned())?;
        pool.request(value).map_err(|_| {
            "Couldn’t reach the connection service. Check your connection and try again.".to_owned()
        })
    })
    .await
    .map_err(|_| "Couldn’t finish that request.".to_owned())?
}

/// Queued files may wait offline, but their recipient must still be paired.
fn paired_peer_name(state: &ServiceState, peer_id: &str) -> Result<String, String> {
    let snapshot = state
        .pool
        .request(json!({ "action": "snapshot" }))
        .map_err(|_| "The connection service is unavailable.".to_owned())?;
    snapshot
        .pointer("/snapshot/peers")
        .and_then(Value::as_array)
        .and_then(|peers| {
            peers
                .iter()
                .find(|peer| peer["id"] == peer_id && peer["paired"] == true)
        })
        .map(|peer| peer["name"].as_str().unwrap_or("Device").to_owned())
        .ok_or_else(|| "Choose a paired device to send a file.".into())
}

/// Native picker, then the queue. Used by the window and the tray. With
/// `folder`, one folder is chosen and sent whole.
pub(crate) fn pick_and_send(
    app: &tauri::AppHandle,
    peer_id: &str,
    folder: bool,
) -> Result<batch::Envelope, String> {
    let state = app.state::<ServiceState>();
    let name = paired_peer_name(&state, peer_id)?;
    let queue = app.state::<BatchState>().0.clone();
    let picker = queue.reserve(peer_id.to_owned(), name.clone())?;
    // Keep this preference in the native process only. Missing folders or
    // unavailable platform paths must not prevent a user from choosing files.
    let directory = state
        .last_picker_directory
        .lock()
        .ok()
        .and_then(|directory| directory.clone())
        .filter(|directory| directory.is_dir())
        .or_else(|| app.path().download_dir().ok().filter(|path| path.is_dir()))
        .or_else(|| app.path().home_dir().ok().filter(|path| path.is_dir()));
    let mut dialog = app.dialog().file().set_title(if folder {
        format!("Send a folder to {name}")
    } else {
        format!("Send files to {name} · up to 32 files")
    });
    if let Some(directory) = directory {
        dialog = dialog.set_directory(directory);
    }
    let picked = if folder {
        dialog.blocking_pick_folder().map(|folder| vec![folder])
    } else {
        dialog.blocking_pick_files()
    };
    let Some(files) = picked else {
        drop(picker);
        return Ok(queue.snapshot());
    };
    let paths = files
        .into_iter()
        .map(|file| {
            file.into_path()
                .map_err(|_| "Choose files stored on this computer.".to_owned())
        })
        .collect::<Result<Vec<_>, _>>()?;
    let selected_directory = paths
        .first()
        .and_then(|path| path.parent())
        .map(std::path::Path::to_path_buf);
    let response = start_batch(&queue, &picker, paths)?;
    if let Ok(mut directory) = state.last_picker_directory.lock() {
        *directory = selected_directory;
    }
    Ok(response)
}

fn start_batch(
    queue: &Arc<batch::Queue>,
    picker: &batch::Picker,
    paths: Vec<PathBuf>,
) -> Result<batch::Envelope, String> {
    let response = queue.start(picker, paths)?;
    let id = response
        .batch
        .as_ref()
        .ok_or("Couldn’t start this batch.")?
        .id
        .clone();
    let queue = queue.clone();
    std::thread::spawn(move || queue.run(id));
    Ok(response)
}

/// One file for a nearby device that is receiving from guests (guest.rs).
/// The path stays in this process; the address comes from Nearby.
#[tauri::command]
async fn select_file_as_guest(
    app: tauri::AppHandle,
    address: String,
) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let Some(file) = app
            .dialog()
            .file()
            .set_title("Send a file as a guest")
            .blocking_pick_file()
        else {
            return Ok(None);
        };
        let path = file
            .into_path()
            .map_err(|_| "Choose a file stored on this computer.".to_owned())?;
        let response = app
            .state::<ServiceState>()
            .pool
            .request(json!({"action":"send_as_guest","address":address,"path":path}))
            .map_err(|_| "Couldn’t reach the connection service.".to_owned())?;
        if response["ok"] != true {
            return Err(response["error"]
                .as_str()
                .unwrap_or("That file couldn’t start.")
                .to_owned());
        }
        Ok(response["result"].as_str().map(str::to_owned))
    })
    .await
    .map_err(|_| "Couldn’t open the file picker.".to_owned())?
}

/// Files for every device in a group. Paths stay in this process; the
/// service sends to connected members now and to the others when they connect.
#[tauri::command]
async fn select_files_for_group(app: tauri::AppHandle, group_id: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<ServiceState>();
        let snapshot = state
            .pool
            .request(json!({"action":"snapshot"}))
            .map_err(|_| "The connection service is unavailable.".to_owned())?;
        let name = snapshot
            .pointer("/snapshot/groups")
            .and_then(Value::as_array)
            .and_then(|groups| groups.iter().find(|g| g["id"] == group_id.as_str()))
            .and_then(|g| g["name"].as_str())
            .ok_or("That group isn’t available any more.")?
            .to_owned();
        let Some(files) = app
            .dialog()
            .file()
            .set_title(format!("Send files to {name} · up to 32 files"))
            .blocking_pick_files()
        else {
            return Ok(json!([]));
        };
        if files.len() > batch::MAX_FILES {
            return Err("Choose between 1 and 32 files.".into());
        }
        let mut results = vec![];
        for file in files {
            let path = file
                .into_path()
                .map_err(|_| "Choose files stored on this computer.".to_owned())?;
            let response = state
                .pool
                .request(json!({"action":"send_to_group","groupId":group_id,"path":path}))
                .map_err(|_| "Couldn’t reach the connection service.".to_owned())?;
            if response["ok"] != true {
                return Err(response["error"]
                    .as_str()
                    .unwrap_or("Those files couldn’t start.")
                    .to_owned());
            }
            let sent: Value = response["result"]
                .as_str()
                .and_then(|text| serde_json::from_str(text).ok())
                .unwrap_or(Value::Null);
            results.push(sent);
        }
        Ok(Value::Array(results))
    })
    .await
    .map_err(|_| "Couldn’t open the file picker.".to_owned())?
}

#[tauri::command]
async fn select_folder(app: tauri::AppHandle, peer_id: String) -> Result<batch::Envelope, String> {
    tauri::async_runtime::spawn_blocking(move || pick_and_send(&app, &peer_id, true))
        .await
        .map_err(|_| "Couldn’t open the folder picker.".to_owned())?
}

#[tauri::command]
async fn select_files(app: tauri::AppHandle, peer_id: String) -> Result<batch::Envelope, String> {
    tauri::async_runtime::spawn_blocking(move || pick_and_send(&app, &peer_id, false))
        .await
        .map_err(|_| "Couldn’t open the file chooser.".to_owned())?
}

/// Files the OS dropped on the window. The paths never left this process;
/// the webview names the drop by its one-time ID and chooses the device.
#[tauri::command]
async fn send_dropped(
    app: tauri::AppHandle,
    drop_id: String,
    peer_id: String,
) -> Result<batch::Envelope, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let paths = app
            .state::<host::HostState>()
            .take_drop(&drop_id)
            .ok_or("Drop those files again.")?;
        if paths.iter().any(|path| !path.is_file()) {
            return Err("Folders can’t be sent yet. Drop the files inside instead.".into());
        }
        let name = paired_peer_name(&app.state::<ServiceState>(), &peer_id)?;
        let queue = app.state::<BatchState>().0.clone();
        let picker = queue.reserve(peer_id, name)?;
        start_batch(&queue, &picker, paths)
    })
    .await
    .map_err(|_| "Couldn’t send those files.".to_owned())?
}

/// One click from the tray: read this PC's clipboard and send it.
pub(crate) fn send_clipboard_now(app: &tauri::AppHandle, peer_id: &str) -> Result<(), String> {
    let text = read_clipboard_text(app)?;
    if text.trim().is_empty() {
        return Err("Your clipboard is empty.".into());
    }
    let response = app
        .state::<ServiceState>()
        .pool
        .request(json!({"action":"send_text","peerId":peer_id,"text":text,"kind":"clipboard"}))
        .map_err(|_| "Couldn’t reach the connection service.".to_owned())?;
    (response["ok"] == true)
        .then_some(())
        .ok_or_else(|| "Couldn’t send the clipboard.".into())
}

/// A received file, resolved inside the receive folder only.
fn received_path(state: &ServiceState, transfer_id: &str) -> Result<PathBuf, String> {
    let snapshot = state
        .pool
        .request(json!({"action":"snapshot"}))
        .map_err(|_| "The connection service is unavailable.")?;
    let name = snapshot["snapshot"]["transfers"]
        .as_array()
        .and_then(|items| {
            items.iter().find(|v| {
                v["id"] == transfer_id && v["direction"] == "receive" && v["status"] == "complete"
            })
        })
        .and_then(|item| item["fileName"].as_str())
        .ok_or("That file isn’t available any more.")?;
    // Files of a received folder are named by their path inside the receive folder.
    oneconnect_core::validate_received_path(name)
        .map_err(|_| "That file isn’t available any more.")?;
    let root = state
        .receive
        .canonicalize()
        .map_err(|_| "The received files folder is missing.")?;
    let path = root
        .join(name)
        .canonicalize()
        .map_err(|_| "That file was moved or deleted.")?;
    if !path.starts_with(&root) {
        return Err("That file isn’t available any more.".into());
    }
    Ok(path)
}

#[tauri::command]
async fn open_received(
    app: tauri::AppHandle,
    transfer_id: String,
    reveal: bool,
) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = received_path(&app.state::<ServiceState>(), &transfer_id)?;
        if reveal || host::runs_code(&path) {
            return app
                .opener()
                .reveal_item_in_dir(&path)
                .map_err(|_| "Couldn’t show that file.".to_owned());
        }
        app.opener()
            .open_path(path.to_string_lossy(), None::<&str>)
            .map_err(|_| "No app on this PC opens that kind of file.".to_owned())
    })
    .await
    .map_err(|_| "Couldn’t open that file.".to_owned())?
}

#[tauri::command]
async fn open_receive_folder(app: tauri::AppHandle) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let folder = app.state::<ServiceState>().receive.clone();
        std::fs::create_dir_all(&folder).map_err(|_| "Couldn’t open the received files folder.")?;
        app.opener()
            .open_path(folder.to_string_lossy(), None::<&str>)
            .map_err(|_| "Couldn’t open the received files folder.".to_owned())
    })
    .await
    .map_err(|_| "Couldn’t open the received files folder.".to_owned())?
}

/// Opens a link that arrived as a message, looked up by ID: the webview
/// cannot ask the host to open arbitrary URLs.
#[tauri::command]
async fn open_link(app: tauri::AppHandle, message_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || open_message_link(&app, &message_id))
        .await
        .map_err(|_| "Couldn’t open that link.".to_owned())?
}

pub(crate) fn open_message_link(app: &tauri::AppHandle, message_id: &str) -> Result<(), String> {
    let snapshot = app
        .state::<ServiceState>()
        .pool
        .request(json!({"action":"snapshot"}))
        .map_err(|_| "The connection service is unavailable.")?;
    let text = snapshot["snapshot"]["messages"]
        .as_array()
        .and_then(|items| items.iter().find(|v| v["id"] == message_id))
        .and_then(|item| item["text"].as_str())
        .ok_or("That link isn’t available any more.")?
        .to_owned();
    let link = host::openable_link(&text).ok_or("Only web links can be opened.")?;
    app.opener()
        .open_url(link, None::<&str>)
        .map_err(|_| "Couldn’t open that link.".to_owned())
}

/// Stop from a notification: this PC stops ringing for that device.
pub(crate) fn stop_ringing_now(app: &tauri::AppHandle, peer_id: &str) {
    let _ = app
        .state::<ServiceState>()
        .pool
        .request(json!({"action":"stop_action","peerId":peer_id,"kind":"ring"}));
}

/// Accept or Decline from a notification. A stale offer is simply gone.
pub(crate) fn answer_file_offer_now(app: &tauri::AppHandle, offer_id: &str, accept: bool) {
    let _ = app
        .state::<ServiceState>()
        .pool
        .request(json!({"action":"answer_file_offer","offerId":offer_id,"accept":accept}));
}

#[tauri::command]
async fn network_report() -> Result<host::NetworkReport, String> {
    tauri::async_runtime::spawn_blocking(host::network_report)
        .await
        .map_err(|_| "Couldn’t check this PC’s network.".to_owned())
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HostSettings {
    autostart: bool,
    notifications: bool,
    global_shortcut: bool,
    /// Read only: without a tray icon, Settings offers Quit.
    tray: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[serde(rename_all = "camelCase")]
struct HostSettingsChange {
    autostart: Option<bool>,
    notifications: Option<bool>,
    global_shortcut: Option<bool>,
}
fn host_settings_now(app: &tauri::AppHandle) -> HostSettings {
    let preferences = app
        .state::<host::HostState>()
        .preferences
        .lock()
        .map(|p| p.clone())
        .unwrap_or_default();
    HostSettings {
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        notifications: preferences.notifications,
        global_shortcut: preferences.global_shortcut,
        tray: app
            .state::<host::HostState>()
            .tray_visible
            .load(std::sync::atomic::Ordering::SeqCst),
    }
}

#[tauri::command]
fn quit_app(app: tauri::AppHandle) {
    host::quit(&app);
}

#[tauri::command]
fn host_settings(app: tauri::AppHandle) -> HostSettings {
    host_settings_now(&app)
}

#[tauri::command]
fn set_host_settings(
    app: tauri::AppHandle,
    change: HostSettingsChange,
) -> Result<HostSettings, String> {
    if let Some(autostart) = change.autostart {
        let manager = app.autolaunch();
        let result = if autostart {
            manager.enable()
        } else {
            manager.disable()
        };
        result.map_err(|_| "Couldn’t change start at sign-in.".to_owned())?;
    }
    if let Some(enabled) = change.global_shortcut {
        host::apply_global_shortcut(&app, enabled)?;
    }
    if change.notifications.is_some() || change.global_shortcut.is_some() {
        let state = app.state::<host::HostState>();
        if let Ok(mut preferences) = state.preferences.lock() {
            if let Some(notifications) = change.notifications {
                preferences.notifications = notifications;
            }
            if let Some(enabled) = change.global_shortcut {
                preferences.global_shortcut = enabled;
            }
        }
        state.save();
    }
    Ok(host_settings_now(&app))
}

#[tauri::command]
async fn publish_library_files(app: tauri::AppHandle, photos: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app
            .dialog()
            .file()
            .set_title("Add to shared library (up to 32 files)");
        if photos {
            dialog = dialog.add_filter(
                "Photos",
                &["jpg", "jpeg", "png", "webp", "gif", "heic", "heif", "avif"],
            );
        }
        let Some(files) = dialog.blocking_pick_files() else {
            return app
                .state::<ServiceState>()
                .pool
                .request(json!({"action":"snapshot"}))
                .map_err(|e| e.to_string());
        };
        if files.len() > 32 {
            return Err("Choose up to 32 files at a time".into());
        }
        for file in files {
            let path = file
                .into_path()
                .map_err(|_| "Choose a file on this computer")?;
            let response = app
                .state::<ServiceState>()
                .pool
                .request(json!({"action":"publish_file","path":path}))
                .map_err(|e| e.to_string())?;
            if response["ok"] != true {
                return Ok(response);
            }
        }
        app.state::<ServiceState>()
            .pool
            .request(json!({"action":"snapshot"}))
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|_| "Could not add shared files".to_owned())?
}

/// Quick actions of the person's own and shared folders (the daemon's pc-settings.json).
#[derive(Deserialize, serde::Serialize)]
struct PcSettings {
    commands: Vec<PcCommand>,
    folders: Vec<String>,
    /// The device beside this PC for shared mouse and keyboard; checked by the daemon.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    share: Option<Value>,
    /// Settings › Bluetooth; unset means on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bluetooth: Option<bool>,
    /// Settings › Keep Bluetooth connected alongside Wi‑Fi; unset means on.
    #[serde(default, rename = "dualLinks", skip_serializing_if = "Option::is_none")]
    dual_links: Option<bool>,
}
#[derive(Deserialize, serde::Serialize)]
struct PcCommand {
    name: String,
    command: String,
}
fn read_pc_settings(app: &tauri::AppHandle) -> Result<Value, String> {
    let response = app
        .state::<ServiceState>()
        .pool
        .request(json!({"action":"pc_settings"}))
        .map_err(|e| e.to_string())?;
    let text = response["result"].as_str().ok_or_else(|| {
        response["error"]
            .as_str()
            .unwrap_or("Service unavailable")
            .to_owned()
    })?;
    serde_json::from_str(text).map_err(|_| "Service unavailable".to_owned())
}
fn write_pc_settings(app: &tauri::AppHandle, settings: Value) -> Result<Value, String> {
    let response = app
        .state::<ServiceState>()
        .pool
        .request(json!({"action":"set_pc_settings","settings":settings}))
        .map_err(|e| e.to_string())?;
    if response["ok"] != true {
        return Err(response["error"]
            .as_str()
            .unwrap_or("Couldn't save")
            .to_owned());
    }
    read_pc_settings(app)
}
#[tauri::command]
async fn pc_settings(app: tauri::AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || read_pc_settings(&app))
        .await
        .map_err(|_| "Service unavailable".to_owned())?
}
#[tauri::command]
async fn set_pc_settings(app: tauri::AppHandle, settings: PcSettings) -> Result<Value, String> {
    let settings = serde_json::to_value(settings).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || write_pc_settings(&app, settings))
        .await
        .map_err(|_| "Couldn't save".to_owned())?
}
/// Choose a folder to share and add it.
#[tauri::command]
async fn add_shared_folder(app: tauri::AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut settings = read_pc_settings(&app)?;
        let Some(folder) = app
            .dialog()
            .file()
            .set_title("Share a folder")
            .blocking_pick_folder()
        else {
            return Ok(settings);
        };
        let path = folder
            .into_path()
            .map_err(|_| "Choose a folder on this computer")?;
        let folders = settings["folders"]
            .as_array_mut()
            .ok_or("Service unavailable")?;
        let path = Value::String(path.display().to_string());
        if !folders.contains(&path) {
            folders.push(path);
        }
        write_pc_settings(&app, settings)
    })
    .await
    .map_err(|_| "Couldn't share that folder".to_owned())?
}

#[tauri::command]
async fn library_preview(
    app: tauri::AppHandle,
    item_id: Option<String>,
    transfer_id: Option<String>,
) -> Result<String, String> {
    use base64::Engine as _;
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<ServiceState>();
        let snapshot = state
            .pool
            .request(json!({"action":"snapshot"}))
            .map_err(|_| "Service unavailable")?;
        let (root, path) = if let Some(id) = item_id {
            let id = uuid::Uuid::parse_str(&id)
                .map_err(|_| "Invalid file")?
                .to_string();
            let item = snapshot["snapshot"]["sharedItems"]
                .as_array()
                .and_then(|items| items.iter().find(|v| v["id"] == id))
                .ok_or("Shared file unavailable")?;
            let root = state.storage.with_extension("shared");
            let path = root.join(format!(
                "{id}-{}",
                item["name"].as_str().ok_or("Invalid file")?
            ));
            (root, path)
        } else if let Some(id) = transfer_id {
            let item = snapshot["snapshot"]["transfers"]
                .as_array()
                .and_then(|items| {
                    items.iter().find(|v| {
                        v["id"] == id && v["direction"] == "receive" && v["status"] == "complete"
                    })
                })
                .ok_or("Download the file first")?;
            (
                state.receive.clone(),
                state
                    .receive
                    .join(item["fileName"].as_str().ok_or("Invalid file")?),
            )
        } else {
            return Err("Choose a file".into());
        };
        let path = path.canonicalize().map_err(|_| "File unavailable")?;
        if !path.starts_with(root.canonicalize().map_err(|_| "File unavailable")?) {
            return Err("Invalid preview".into());
        }
        let mime = match path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "jpg" | "jpeg" => "image/jpeg",
            "png" => "image/png",
            "webp" => "image/webp",
            "gif" => "image/gif",
            _ => return Err("This photo format cannot be previewed".into()),
        };
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|_| "Could not open photo")?
            .take(8 * 1024 * 1024 + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "Could not read photo")?;
        if bytes.len() > 8 * 1024 * 1024 {
            return Err("Preview is limited to photos under 8 MB".into());
        }
        Ok(format!(
            "data:{mime};base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes)
        ))
    })
    .await
    .map_err(|_| "Could not preview photo".to_owned())?
}

#[tauri::command]
async fn batch_snapshot(app: tauri::AppHandle) -> Result<batch::Envelope, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<BatchState>().0.snapshot())
        .await
        .map_err(|_| "Couldn’t read your file queue.".into())
}

#[tauri::command]
async fn cancel_batch(app: tauri::AppHandle, batch_id: String) -> Result<batch::Envelope, String> {
    tauri::async_runtime::spawn_blocking(move || app.state::<BatchState>().0.cancel(&batch_id))
        .await
        .map_err(|_| "Couldn’t cancel this batch.".to_owned())?
}

fn read_clipboard_text(app: &tauri::AppHandle) -> Result<String, String> {
    let state = app.state::<ClipboardState>();
    let mut guard = state
        .0
        .lock()
        .map_err(|_| "Please restart OneConnect.".to_owned())?;
    if guard.is_none() {
        *guard = Some(
            arboard::Clipboard::new()
                .map_err(|_| "This desktop session doesn’t allow clipboard access.".to_owned())?,
        );
    }
    let clipboard = guard
        .as_mut()
        .ok_or_else(|| "Couldn’t open the clipboard.".to_owned())?;
    match clipboard.get_text() {
        Ok(text) if text.len() <= 32_768 => Ok(text),
        Ok(_) => {
            Err("That clipboard is too large to share. Choose a smaller piece of text.".into())
        }
        Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
        Err(_) => Err("Couldn’t read the clipboard. Copy some text, then try again.".into()),
    }
}

#[tauri::command]
async fn read_clipboard(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || read_clipboard_text(&app))
        .await
        .map_err(|_| "Couldn’t read the clipboard.".to_owned())?
}

#[tauri::command]
async fn write_clipboard(app: tauri::AppHandle, text: String) -> Result<(), String> {
    if text.len() > 32_768 {
        return Err("That text is too large for this clipboard action.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<ClipboardState>();
        let mut guard = state
            .0
            .lock()
            .map_err(|_| "Please restart OneConnect.".to_owned())?;
        if guard.is_none() {
            *guard =
                Some(arboard::Clipboard::new().map_err(|_| {
                    "This desktop session doesn’t allow clipboard access.".to_owned()
                })?);
        }
        let clipboard = guard
            .as_mut()
            .ok_or_else(|| "Couldn’t open the clipboard.".to_owned())?;
        clipboard
            .set_text(text)
            .map_err(|_| "Couldn’t copy that text. Please try again.".to_owned())
    })
    .await
    .map_err(|_| "Couldn’t copy that text.".to_owned())?
}

fn main() {
    let app = tauri::Builder::default()
        // First, so a second launch only forwards its arguments here.
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            host::handle_args(app, &args);
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![host::BACKGROUND_ARG]),
        ))
        .on_window_event(|window, event| match event {
            #[cfg(windows)]
            tauri::WindowEvent::Focused(active) => memory::set_active(window, *active),
            tauri::WindowEvent::Destroyed if window.label() == host::MAIN => {
                window.state::<subscriptions::Subscriptions>().stop(None);
                host::window_closed(window.app_handle());
            }
            tauri::WindowEvent::DragDrop(drop) => {
                let scale = window.scale_factor().unwrap_or(1.0);
                let at = |position: &tauri::PhysicalPosition<f64>| {
                    let logical = position.to_logical::<f64>(scale);
                    Some((logical.x, logical.y))
                };
                let payload = match drop {
                    tauri::DragDropEvent::Enter { position, .. }
                    | tauri::DragDropEvent::Over { position } => {
                        host::drop_payload("over", at(position), json!({}))
                    }
                    tauri::DragDropEvent::Drop { paths, position } => {
                        let id = window
                            .state::<host::HostState>()
                            .remember_drop(paths.clone());
                        host::drop_payload(
                            "drop",
                            at(position),
                            json!({ "id": id, "count": paths.len() }),
                        )
                    }
                    _ => host::drop_payload("leave", None, json!({})),
                };
                let _ = window.emit_to(window.label(), "oneconnect://drop", payload);
            }
            _ => {}
        })
        .setup(|app| {
            let storage = app.path().app_config_dir()?;
            std::fs::create_dir_all(&storage)?;
            let receive = app
                .path()
                .download_dir()
                .unwrap_or(app.path().home_dir()?)
                .join("OneConnect");
            let filename = if cfg!(windows) {
                "oneconnect-daemon.exe"
            } else {
                "oneconnect-daemon"
            };
            let resource_binary = app.path().resource_dir()?.join("binaries").join(filename);
            // Installed builds must use their packaged service, never a path
            // captured from the developer's source checkout.
            let binary = if cfg!(debug_assertions) && !resource_binary.is_file() {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("binaries")
                    .join(filename)
            } else {
                resource_binary
            };
            let pool = Arc::new(Pool::new(&storage)?);
            app.manage(subscriptions::Subscriptions::default());
            app.manage(BatchState(batch::Queue::new(std::sync::Arc::new(
                BatchBackend { pool: pool.clone() },
            ))));
            let (host_state, first_run) = host::HostState::load(&storage);
            app.manage(host_state);
            app.manage(ServiceState {
                storage: storage.clone(),
                pool,
                receive,
                binary,
                last_launch: Mutex::new(None),
                last_picker_directory: Mutex::new(None),
            });
            // Keep ownership alive for Linux clipboard sessions without a manager.
            // Creation and text access stay lazy, behind explicit user actions.
            app.manage(ClipboardState(Mutex::new(None)));
            // Start at sign-in is on by default after the first run (plan §6.0).
            if first_run && !cfg!(debug_assertions) {
                let _ = app.autolaunch().enable();
            }
            let handle = app.handle().clone();
            let shortcut = handle
                .state::<host::HostState>()
                .preferences
                .lock()
                .map(|p| p.global_shortcut)
                .unwrap_or(false);
            if shortcut {
                let _ = host::apply_global_shortcut(&handle, true);
            }
            // Release builds behave like an app, not a web page (see memory::lock_down).
            #[cfg(windows)]
            if !cfg!(debug_assertions) {
                if let Some(view) = handle.get_webview_window("main") {
                    memory::lock_down(&view);
                }
            }
            let tray = match host::create_tray(&handle) {
                Ok(()) => host::tray_host_available(),
                Err(error) => {
                    eprintln!("OneConnect tray unavailable: {error}");
                    false
                }
            };
            // Without a tray (GNOME without AppIndicator), the launcher is the
            // way back in, a notification says it is still running, and
            // Settings offers Quit.
            handle
                .state::<host::HostState>()
                .tray_visible
                .store(tray, std::sync::atomic::Ordering::SeqCst);
            host::watch(handle.clone(), storage, |app| {
                let _ = launch_service(&app.state::<ServiceState>());
            });
            let args: Vec<String> = std::env::args().collect();
            if args.iter().any(|arg| arg == host::BACKGROUND_ARG) {
                // Tray only: launch the service so devices can reach this PC.
                let _ = launch_service(&handle.state::<ServiceState>());
            } else {
                host::handle_args(&handle, &args);
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            connection_addresses,
            create_pairing_code,
            revoke_pairing_code,
            service_snapshot,
            subscribe_service,
            unsubscribe_service,
            service_action,
            select_files,
            select_folder,
            select_files_for_group,
            select_file_as_guest,
            send_dropped,
            batch_snapshot,
            publish_library_files,
            library_preview,
            pc_settings,
            set_pc_settings,
            add_shared_folder,
            cancel_batch,
            read_clipboard,
            write_clipboard,
            open_received,
            open_receive_folder,
            open_link,
            network_report,
            host_settings,
            set_host_settings,
            quit_app
        ])
        .build(tauri::generate_context!())
        .expect("OneConnect could not start");
    app.run(|app, event| {
        // Closing the window destroys its webview; OneConnect keeps running
        // in the tray until Quit.
        if let tauri::RunEvent::ExitRequested { api, code, .. } = event {
            if code.is_none() && !app.state::<host::HostState>().quitting() {
                api.prevent_exit();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn webview_cannot_supply_arbitrary_file_paths_or_privileged_actions() {
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"send_file","peerId":"peer","path":"/private/key"})
        )
        .is_err());
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"connect","address":"127.0.0.1:1","path":"/private/key"})
        )
        .is_err());
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"send_text","peerId":"peer","text":"hello","kind":"text"})
        )
        .is_ok());
        for request in [
            json!({"action":"revision"}),
            json!({"action":"request_grant","peerId":"peer","feature":"library"}),
            json!({"action":"dismiss_grant_request","requestId":"request"}),
            json!({"action":"mark_opened","messageId":"message"}),
            json!({"action":"test_connection","peerId":"peer"}),
            json!({"action":"set_history_retention","days":7}),
            json!({"action":"clear_history"}),
            json!({"action":"answer_file_offer","offerId":"offer","accept":true}),
            json!({"action":"set_permission","peerId":"peer","permission":"files","value":"ask"}),
        ] {
            let parsed = serde_json::from_value::<ServiceAction>(request.clone()).unwrap();
            assert_eq!(serde_json::to_value(parsed).unwrap(), request);
        }
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"request_grant","peerId":"peer","feature":"shell"})
        )
        .is_err());
        assert!(
            serde_json::from_value::<ServiceAction>(json!({"action":"network_changed"})).is_err()
        );
    }

    #[test]
    fn permissions_allow_only_supported_feature_grants() {
        for feature in [
            "files",
            "text",
            "battery",
            "clipboard",
            "library",
            "media",
            "ring",
            "lock",
            "awake",
            "open",
            "status",
            "notifications",
            "input",
            "commands",
            "photos",
            "proximity",
            "calls",
            "screenshots",
        ] {
            let request = json!({"action":"set_permission","peerId":"peer","permission":feature,"value":"allow"});
            let parsed = serde_json::from_value::<ServiceAction>(request.clone()).unwrap();
            assert_eq!(serde_json::to_value(parsed).unwrap(), request);
        }
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"set_battery","level":99,"charging":true})
        )
        .is_err());
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"set_permission","peerId":"peer","permission":"shell","value":"allow"})
        )
        .is_err());
        for feature in [
            "status",
            "notifications",
            "input",
            "commands",
            "photos",
            "calls",
            "screenshots",
        ] {
            assert!(serde_json::from_value::<ServiceAction>(json!({"action":"set_permission","peerId":"peer","permission":feature,"value":"allow"})).is_ok());
            assert!(serde_json::from_value::<ServiceAction>(
                json!({"action":"request_grant","peerId":"peer","feature":feature})
            )
            .is_ok());
        }
        assert!(serde_json::from_value::<ServiceAction>(json!({"action":"channel_send","peerId":"peer","channel":"volume","key":"set","body":{"level":40}})).is_ok());
        // The window types on another device, but never moves its pointer or clicks.
        let input = |key: &str| {
            serde_json::from_value::<ServiceAction>(json!({"action":"channel_send","peerId":"peer","channel":"input","key":key,"body":{}})).unwrap()
        };
        assert!(input("text").allowed() && input("key").allowed());
        assert!(
            !input("move").allowed() && !input("click").allowed() && !input("scroll").allowed()
        );
        // Nor does it send call events.
        assert!(serde_json::from_value::<ServiceAction>(json!({"action":"channel_send","peerId":"peer","channel":"calls","key":"state","body":{}})).is_err());
        for kind in ["ring", "lock", "awake"] {
            assert!(serde_json::from_value::<ServiceAction>(
                json!({"action":"set_permission","peerId":"peer","permission":kind,"value":"allow"})
            )
            .is_ok());
            assert!(serde_json::from_value::<ServiceAction>(
                json!({"action":"request_action","peerId":"peer","kind":kind,"active":true})
            )
            .is_ok());
            assert!(serde_json::from_value::<ServiceAction>(
                json!({"action":"stop_action","peerId":"peer","kind":kind})
            )
            .is_ok());
        }
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"request_action","peerId":"peer","kind":"shutdown","active":true})
        )
        .is_err());
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"set_permission","peerId":"peer","permission":"text","value":"always"})
        )
        .is_err());
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"set_permission","peerId":"peer","permission":"text","value":true})
        )
        .is_err());
    }

    #[test]
    fn every_permission_switch_reaches_the_service_and_persists() {
        use oneconnect_core::{Engine, EngineConfig};
        let dir = tempfile::tempdir().unwrap();
        let config = EngineConfig {
            storage_dir: dir.path().join("pc"),
            receive_dir: dir.path().join("received"),
            bind_address: "127.0.0.1".into(),
            ..Default::default()
        };
        let pc = Engine::start(config.clone()).unwrap();
        let phone = Engine::start(EngineConfig {
            storage_dir: dir.path().join("phone"),
            receive_dir: dir.path().join("phone-received"),
            bind_address: "127.0.0.1".into(),
            ..Default::default()
        })
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        let wait = |ready: &dyn Fn() -> bool| {
            while !ready() {
                assert!(Instant::now() < deadline, "Permission fixture did not pair");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        phone
            .connect(&format!("127.0.0.1:{}", pc.snapshot().local_device.port))
            .unwrap();
        wait(&|| {
            !pc.snapshot().pairing_requests.is_empty()
                && !phone.snapshot().pairing_requests.is_empty()
        });
        pc.approve_pairing(&pc.snapshot().pairing_requests[0].id)
            .unwrap();
        phone
            .approve_pairing(&phone.snapshot().pairing_requests[0].id)
            .unwrap();
        wait(&|| {
            pc.snapshot().peers.iter().any(|p| p.paired)
                && phone.snapshot().peers.iter().any(|p| p.paired)
        });
        let peer = phone.snapshot().local_device.id;
        phone.stop();
        let permissions = [
            ("files", "receiveFiles"),
            ("text", "receiveText"),
            ("battery", "shareBattery"),
            ("clipboard", "syncClipboard"),
            ("library", "shareLibrary"),
            ("media", "shareMedia"),
            ("ring", "ringDevice"),
            ("lock", "lockDevice"),
            ("awake", "keepAwake"),
            ("open", "openLinks"),
            ("status", "shareStatus"),
            ("notifications", "shareNotifications"),
            ("input", "remoteInput"),
            ("commands", "runCommands"),
            ("photos", "sharePhotos"),
            ("proximity", "lockWhenAway"),
            ("calls", "pauseForCalls"),
            ("screenshots", "sendScreenshots"),
        ];
        for (feature, field) in permissions {
            // Decode exactly as the native command does, then use the actual
            // daemon dispatcher and trust store with disposable paired devices.
            for value in ["block", "allow"] {
                let action: ServiceAction = serde_json::from_value(json!({
                    "action":"set_permission", "peerId":peer, "permission":feature, "value":value,
                }))
                .unwrap();
                let response =
                    oneconnect_daemon::dispatch(&pc, serde_json::to_value(action).unwrap());
                assert_eq!(response["ok"], true, "{feature}: {response}");
                assert_eq!(
                    response["snapshot"]["peers"][0]["permissions"][field],
                    value == "allow",
                    "{feature}"
                );
            }
        }
        pc.stop();
        drop(pc);
        let restarted = Engine::start(config).unwrap();
        let saved = serde_json::to_value(
            restarted
                .snapshot()
                .peers
                .into_iter()
                .find(|p| p.id == peer)
                .unwrap()
                .permissions,
        )
        .unwrap();
        for (_, field) in permissions {
            assert_eq!(saved[field], true, "{field} was not saved");
        }
        restarted.stop();
    }
}
