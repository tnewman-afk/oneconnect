// SPDX-License-Identifier: GPL-3.0-only
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod addresses;
mod batch;
#[cfg(windows)]
mod memory;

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
use tauri::{ipc::Channel, Manager, State};
use tauri_plugin_dialog::DialogExt;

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
        let response = self
            .pool
            .request(json!({"action":"send_file","peerId":peer,"path":path}))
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
}

#[derive(Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
enum PermissionDecision {
    Allow,
    Block,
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
/// fresh snapshot. Ends when the webview's channel goes away.
#[tauri::command]
fn subscribe_service(app: tauri::AppHandle, channel: Channel<Value>) {
    std::thread::spawn(move || {
        let storage = app.state::<ServiceState>().storage.clone();
        let mut open = true;
        let mut delay = Duration::from_millis(250);
        while open {
            let mut delivered = false;
            let result = Client::subscribe(&storage, |frame| {
                delivered = true;
                open = channel.send(frame).is_ok();
                open
            });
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
            std::thread::sleep(delay);
            delay = (delay * 2).min(Duration::from_secs(5));
        }
    });
}

#[tauri::command]
async fn service_action(
    state: State<'_, ServiceState>,
    request: ServiceAction,
) -> Result<Value, String> {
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

#[tauri::command]
async fn select_files(app: tauri::AppHandle, peer_id: String) -> Result<batch::Envelope, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<ServiceState>();
        let snapshot = state
            .pool
            .request(json!({ "action": "snapshot" }))
            .map_err(|_| "The connection service is unavailable.".to_owned())?;
        let allowed = snapshot
            .pointer("/snapshot/peers")
            .and_then(Value::as_array)
            .is_some_and(|peers| {
                peers.iter().any(|peer| {
                    peer["id"] == peer_id && peer["paired"] == true && peer["online"] == true
                })
            });
        if !allowed {
            return Err("Choose an online, paired device to send a file.".into());
        }
        let name = snapshot
            .pointer("/snapshot/peers")
            .and_then(Value::as_array)
            .and_then(|peers| peers.iter().find(|peer| peer["id"] == peer_id))
            .and_then(|peer| peer["name"].as_str())
            .unwrap_or("Device")
            .to_owned();
        let queue = app.state::<BatchState>().0.clone();
        let picker = queue.reserve(peer_id, name.clone())?;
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
        let mut dialog = app
            .dialog()
            .file()
            .set_title(format!("Send files to {name} · up to 32 files"));
        if let Some(directory) = directory {
            dialog = dialog.set_directory(directory);
        }
        let Some(files) = dialog.blocking_pick_files() else {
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
        let response = queue.start(&picker, paths)?;
        let id = response
            .batch
            .as_ref()
            .ok_or("Couldn’t start this batch.")?
            .id
            .clone();
        if let Ok(mut directory) = state.last_picker_directory.lock() {
            *directory = selected_directory;
        }
        std::thread::spawn(move || queue.run(id));
        Ok(response)
    })
    .await
    .map_err(|_| "Couldn’t open the file chooser.".to_owned())?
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

#[tauri::command]
async fn read_clipboard(app: tauri::AppHandle) -> Result<String, String> {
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
        match clipboard.get_text() {
            Ok(text) if text.len() <= 32_768 => Ok(text),
            Ok(_) => {
                Err("That clipboard is too large to share. Choose a smaller piece of text.".into())
            }
            Err(arboard::Error::ContentNotAvailable) => Ok(String::new()),
            Err(_) => Err("Couldn’t read the clipboard. Copy some text, then try again.".into()),
        }
    })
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
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|_window, _event| {
            #[cfg(windows)]
            if let tauri::WindowEvent::Focused(active) = _event {
                memory::set_active(_window, *active);
            }
        })
        .setup(|app| {
            let storage = app.path().app_config_dir()?;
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
            app.manage(BatchState(batch::Queue::new(std::sync::Arc::new(
                BatchBackend { pool: pool.clone() },
            ))));
            app.manage(ServiceState {
                storage,
                pool,
                receive,
                binary,
                last_launch: Mutex::new(None),
                last_picker_directory: Mutex::new(None),
            });
            // Keep ownership alive for Linux clipboard sessions without a manager.
            // Creation and text access stay lazy, behind explicit user actions.
            app.manage(ClipboardState(Mutex::new(None)));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            connection_addresses,
            create_pairing_code,
            revoke_pairing_code,
            service_snapshot,
            subscribe_service,
            service_action,
            select_files,
            batch_snapshot,
            publish_library_files,
            library_preview,
            cancel_batch,
            read_clipboard,
            write_clipboard
        ])
        .run(tauri::generate_context!())
        .expect("OneConnect could not start");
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
        for feature in ["files", "text", "battery", "clipboard", "library", "media"] {
            let request = json!({"action":"set_permission","peerId":"peer","permission":feature,"value":"allow"});
            let parsed = serde_json::from_value::<ServiceAction>(request.clone()).unwrap();
            assert_eq!(serde_json::to_value(parsed).unwrap(), request);
        }
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"set_battery","level":99,"charging":true})
        )
        .is_err());
        assert!(serde_json::from_value::<ServiceAction>(json!({"action":"set_permission","peerId":"peer","permission":"commands","value":"allow"})).is_err());
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"set_permission","peerId":"peer","permission":"text","value":"always"})
        )
        .is_err());
        assert!(serde_json::from_value::<ServiceAction>(
            json!({"action":"set_permission","peerId":"peer","permission":"text","value":true})
        )
        .is_err());
    }
}
