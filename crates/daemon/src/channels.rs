// SPDX-License-Identifier: GPL-3.0-only
//! This computer's side of the engine's channels: its volume, pausing media
//! while a phone has a call, the touchpad, keyboard and presenter, quick
//! actions and shared folders. Every request that acts here checks that this
//! computer allowed the sender (`granted`) and the current grant again.
use oneconnect_core::{ChannelMessage, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    path::{Component, Path, PathBuf},
    sync::{Mutex, OnceLock, Weak},
    time::Duration,
};

/// What the person set up on this computer: quick actions of their own and
/// folders to share. Kept beside the engine's state.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub commands: Vec<CustomCommand>,
    pub folders: Vec<String>,
    /// Apps whose notifications this PC no longer forwards (asked from a device).
    pub muted_apps: Vec<String>,
    /// The device beside this PC for shared mouse and keyboard (4.7).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<crate::share::ShareInput>,
    /// Settings › Bluetooth; unset means on (crate::bluetooth::enabled).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bluetooth: Option<bool>,
    /// Settings › Keep Bluetooth connected alongside Wi‑Fi; unset means on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dual_links: Option<bool>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CustomCommand {
    pub name: String,
    pub command: String,
}

/// Built-in quick actions: id, whether the phone asks first.
const PRESETS: [(&str, bool); 4] = [
    ("lock", false),
    ("sleep", true),
    ("shutdown", true),
    ("mute", false),
];
const MAX_COMMANDS: usize = 20;
const MAX_FOLDERS: usize = 20;
const MAX_ENTRIES: usize = 300;

static STORAGE: OnceLock<PathBuf> = OnceLock::new();
static SETTINGS: Mutex<Option<Settings>> = Mutex::new(None);

/// This PC's state folder, for small files of other modules.
pub fn storage() -> Option<&'static Path> {
    STORAGE.get().map(PathBuf::as_path)
}
fn settings_path() -> Option<PathBuf> {
    STORAGE.get().map(|dir| dir.join("pc-settings.json"))
}
pub fn settings() -> Settings {
    let mut cached = SETTINGS.lock().unwrap_or_else(|p| p.into_inner());
    cached
        .get_or_insert_with(|| {
            settings_path()
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                .unwrap_or_default()
        })
        .clone()
}
fn validate(settings: &Settings) -> anyhow::Result<()> {
    anyhow::ensure!(
        settings.commands.len() <= MAX_COMMANDS
            && settings.commands.iter().all(|c| {
                !c.name.trim().is_empty()
                    && c.name.chars().count() <= 40
                    && !c.command.trim().is_empty()
                    && c.command.len() <= 2000
            }),
        "Each quick action needs a name (up to 40 characters) and a command"
    );
    anyhow::ensure!(
        settings.folders.len() <= MAX_FOLDERS
            && settings.folders.iter().all(|f| Path::new(f).is_absolute()),
        "Shared folders must be full paths"
    );
    anyhow::ensure!(
        settings.muted_apps.len() <= 100 && settings.muted_apps.iter().all(|a| a.len() <= 200),
        "Too many muted apps"
    );
    anyhow::ensure!(
        settings
            .share
            .as_ref()
            .is_none_or(|s| !s.peer_id.is_empty() && s.peer_id.len() <= 128),
        "Choose a device to share with"
    );
    Ok(())
}
/// Save new settings and share the new lists at once.
pub fn save(engine: &Engine, mut new: Settings) -> anyhow::Result<()> {
    // Muted apps are set from devices, not from the settings screen.
    if new.muted_apps.is_empty() {
        new.muted_apps = settings().muted_apps;
    }
    validate(&new)?;
    let path = settings_path().ok_or_else(|| anyhow::anyhow!("Not ready yet"))?;
    std::fs::write(&path, serde_json::to_vec_pretty(&new)?)?;
    engine.set_dual_links(crate::bluetooth::dual_links(&new));
    *SETTINGS.lock().unwrap_or_else(|p| p.into_inner()) = Some(new);
    publish(engine);
    Ok(())
}

fn folder_roots(settings: &Settings) -> Vec<(String, PathBuf)> {
    settings
        .folders
        .iter()
        .enumerate()
        .map(|(i, f)| (format!("f{i}"), PathBuf::from(f)))
        .collect()
}
fn publish(engine: &Engine) {
    let settings = settings();
    let mut items: Vec<Value> = PRESETS
        .iter()
        .map(|(id, confirm)| json!({ "id": id, "confirm": confirm }))
        .collect();
    items.extend(
        settings
            .commands
            .iter()
            .enumerate()
            .map(|(i, c)| json!({ "id": format!("custom:{i}"), "name": c.name, "confirm": true })),
    );
    let _ = engine.channel_set("commands", "list", Some(json!({ "items": items })));
    let roots: Vec<Value> = folder_roots(&settings)
        .into_iter()
        .map(|(id, path)| {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            json!({ "id": id, "name": name })
        })
        .collect();
    let _ = engine.channel_set("folders", "roots", Some(json!({ "items": roots })));
    // A tablet shapes its drawing area to this screen.
    if let Some((w, h)) = crate::pen::screen() {
        let _ = engine.channel_set("pen", "screen", Some(json!({ "w": w, "h": h })));
    }
}

pub async fn monitor(engine: Weak<Engine>, storage: PathBuf) {
    let _ = STORAGE.set(storage);
    let Some(first) = engine.upgrade() else {
        return;
    };
    let signal = first.channel_signal();
    publish(&first);
    drop(first);
    let mut last_volume: Option<Value> = None;
    // Players paused for each phone's call, to resume afterwards.
    let mut paused: Vec<(String, String)> = vec![];
    loop {
        tokio::select! {
            _ = signal.notified() => {}
            _ = tokio::time::sleep(Duration::from_secs(2)) => {}
        }
        let Some(engine) = engine.upgrade() else {
            break;
        };
        for message in engine.take_channel_messages() {
            handle(&engine, message, &mut paused).await;
        }
        crate::pen::tidy();
        // Volume is read only while a device may see it.
        let volume = if engine.channel_audience("volume").is_empty() {
            None
        } else {
            sys::volume().await.ok()
        };
        if volume != last_volume {
            let _ = engine.channel_set("volume", "output", volume.clone());
            last_volume = volume;
        }
    }
}

async fn handle(
    engine: &std::sync::Arc<Engine>,
    message: ChannelMessage,
    paused: &mut Vec<(String, String)>,
) {
    let ChannelMessage {
        peer_id,
        channel,
        key,
        body,
        granted,
    } = message;
    // Requests act on this computer: only from devices it allowed, still allowed now.
    if !granted || !engine.channel_allowed(&peer_id, &channel) {
        return;
    }
    let reply = |key: &str, body: Value| {
        let _ = engine.channel_send(&peer_id, &channel, key, body);
    };
    match (channel.as_str(), key.as_str()) {
        ("volume", "set") => {
            let level = body["level"].as_u64().map(|l| l.min(100) as u8);
            let muted = body["muted"].as_bool();
            if let Err(error) = sys::set_volume(level, muted).await {
                reply("error", json!({ "error": error }));
            }
        }
        ("calls", "state") => {
            let pause = engine
                .snapshot()
                .peers
                .iter()
                .any(|p| p.id == peer_id && p.permissions.pause_for_calls);
            match body["state"].as_str() {
                Some("ringing" | "call") if pause => {
                    if !paused.iter().any(|(p, _)| *p == peer_id) {
                        if let Some(player) = crate::media::pause_playing().await {
                            paused.push((peer_id.clone(), player));
                        }
                    }
                }
                Some("idle") => {
                    if let Some(i) = paused.iter().position(|(p, _)| *p == peer_id) {
                        let (_, player) = paused.remove(i);
                        crate::media::resume(player).await;
                    }
                }
                _ => {}
            }
        }
        ("input", _) => {
            if let Some(event) = input_event(&key, &body) {
                for event in with_held(event) {
                    let _ = sys::input(event).await;
                }
            }
        }
        // A device seeing this PC's notifications: dismiss one, or stop seeing an app's.
        ("notifications", "dismiss") => {
            let key = body["key"].as_str().unwrap_or_default();
            if crate::notes::with_shared(|s| s.remove(key)) {
                let _ = engine.channel_set("notifications", key, None);
            }
        }
        ("notifications", "mute") => {
            let Some(app) = body["app"]
                .as_str()
                .filter(|a| !a.is_empty() && a.len() <= 200)
            else {
                return;
            };
            let mut next = settings();
            if !next.muted_apps.iter().any(|a| a == app) {
                next.muted_apps.push(app.to_owned());
                if save(engine, next).is_err() {
                    return;
                }
            }
            for key in crate::notes::with_shared(|s| s.remove_app(app)) {
                let _ = engine.channel_set("notifications", &key, None);
            }
        }
        // A tablet's pen (4.6): samples become pen input here; the tablet hears why if they can't.
        ("pen", "events") => {
            if let Err(error) = crate::pen::apply(&crate::pen::samples(&body)) {
                reply("error", json!({ "error": error }));
            }
        }
        ("commands", "run") => {
            let id = body["id"].as_str().unwrap_or_default().to_owned();
            let outcome = run_command(&id).await;
            reply("result", json!({ "id": id, "error": outcome.err() }));
        }
        ("clipboard", "image") => {
            if let Some(name) = body["name"].as_str() {
                crate::clipboard::expect_image(&peer_id, name);
            }
        }
        ("folders", "list") => {
            let request = body["request"].as_str().unwrap_or_default();
            let root = body["root"].as_str().unwrap_or_default();
            let path = body["path"].as_str().unwrap_or_default();
            let listing = match resolve(root, path) {
                Ok(dir) => list(&dir).map_err(|e| e.to_string()),
                Err(error) => Err(error),
            };
            let (entries, error) = match listing {
                Ok(entries) => (entries, None),
                Err(error) => (vec![], Some(error)),
            };
            reply(
                "listing",
                json!({ "request": request, "root": root, "path": path, "entries": entries, "error": error }),
            );
        }
        ("folders", "get") => {
            let root = body["root"].as_str().unwrap_or_default();
            let path = body["path"].as_str().unwrap_or_default();
            let sent = resolve(root, path).and_then(|file| {
                if file.is_file() {
                    Ok(file)
                } else {
                    Err("That isn't a file".into())
                }
            });
            let error = match sent {
                Ok(file) => engine
                    .send_file(&peer_id, &file)
                    .err()
                    .map(|e| e.to_string()),
                Err(error) => Some(error),
            };
            if let Some(error) = error {
                reply("error", json!({ "error": error }));
            }
        }
        _ => {}
    }
}

/// A shared folder path from another device: relative, no `..`, inside the root.
fn resolve(root: &str, path: &str) -> Result<PathBuf, String> {
    let (_, base) = folder_roots(&settings())
        .into_iter()
        .find(|(id, _)| id == root)
        .ok_or("That folder is no longer shared")?;
    let relative = Path::new(path);
    if path.len() > 1024
        || !relative
            .components()
            .all(|c| matches!(c, Component::Normal(_)))
    {
        return Err("That path isn't in a shared folder".into());
    }
    let full = base.join(relative);
    // Links can't lead outside the shared folder.
    let (Ok(real), Ok(real_base)) = (full.canonicalize(), base.canonicalize()) else {
        return Err("That file or folder no longer exists".into());
    };
    if !real.starts_with(&real_base) {
        return Err("That path isn't in a shared folder".into());
    }
    Ok(real)
}
fn list(dir: &Path) -> std::io::Result<Vec<Value>> {
    let mut entries = vec![];
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let meta = entry.metadata()?;
        entries.push((meta.is_dir(), name, meta.len()));
    }
    entries.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    Ok(entries
        .into_iter()
        .take(MAX_ENTRIES)
        .map(|(dir, name, size)| json!({ "name": name, "dir": dir, "size": if dir { 0 } else { size } }))
        .collect())
}

async fn run_command(id: &str) -> Result<(), String> {
    match id {
        "lock" => crate::actions::lock_now().await,
        "sleep" => sys::sleep().await,
        "shutdown" => sys::shutdown().await,
        "mute" => {
            let muted = sys::volume().await?["muted"].as_bool().unwrap_or(false);
            sys::set_volume(None, Some(!muted)).await
        }
        custom => {
            let index: usize = custom
                .strip_prefix("custom:")
                .and_then(|i| i.parse().ok())
                .ok_or("Unknown quick action")?;
            let command = settings()
                .commands
                .get(index)
                .cloned()
                .ok_or("That quick action was removed")?;
            sys::shell(&command.command).await
        }
    }
}

/// Touchpad, keyboard and presenter input, checked before it reaches the OS.
#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    Move(i32, i32),
    Scroll(i32, i32),
    Click(Button, bool),
    Text(String),
    Key(&'static str),
    /// Shared mouse and keyboard (4.7): a button or physical key held or let go,
    /// the pointer placed on the screen (0–1 each way), and letting go of everything.
    Button(Button, bool),
    KeyCode(&'static str, bool),
    MoveTo(f64, f64),
    Release,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Button {
    Left,
    Right,
    Middle,
}
/// Keys a phone may press; presenter keys among them.
pub const KEYS: [&str; 17] = [
    "enter",
    "backspace",
    "delete",
    "escape",
    "tab",
    "space",
    "left",
    "right",
    "up",
    "down",
    "home",
    "end",
    "pageUp",
    "pageDown",
    "f5",
    "b",
    "volumeMute",
];
pub fn input_event(key: &str, body: &Value) -> Option<Input> {
    let delta = |name: &str| {
        body[name]
            .as_f64()
            .map(|v| v.clamp(-2000.0, 2000.0).round() as i32)
            .unwrap_or(0)
    };
    match key {
        "move" => Some(Input::Move(delta("dx"), delta("dy"))),
        "scroll" => Some(Input::Scroll(delta("dx"), delta("dy"))),
        "click" => Some(Input::Click(
            match body["button"].as_str() {
                Some("right") => Button::Right,
                Some("middle") => Button::Middle,
                _ => Button::Left,
            },
            body["double"].as_bool().unwrap_or(false),
        )),
        "text" => body["text"]
            .as_str()
            .filter(|t| !t.is_empty() && t.chars().count() <= 500)
            .map(|t| {
                Input::Text(
                    t.chars()
                        .filter(|c| !c.is_control() || *c == '\n')
                        .collect(),
                )
            }),
        "key" => KEYS
            .iter()
            .find(|k| Some(**k) == body["key"].as_str())
            .map(|k| Input::Key(k)),
        "button" => Some(Input::Button(
            match body["button"].as_str() {
                Some("right") => Button::Right,
                Some("middle") => Button::Middle,
                _ => Button::Left,
            },
            body["down"].as_bool()?,
        )),
        "keyCode" => crate::keymap::by_code(body["code"].as_str()?)
            .map(|k| Input::KeyCode(k.0, body["down"].as_bool().unwrap_or(false))),
        "moveTo" => {
            let unit = |name: &str| {
                body[name]
                    .as_f64()
                    .filter(|v| v.is_finite())
                    .map(|v| v.clamp(0.0, 1.0))
            };
            Some(Input::MoveTo(unit("x")?, unit("y")?))
        }
        "release" => Some(Input::Release),
        _ => None,
    }
}

/// Buttons and keys a controlling PC is holding here, so they can all be let go
/// when it stops (no stuck Shift after the pointer goes back).
static HELD: std::sync::Mutex<(Vec<Button>, Vec<&'static str>)> =
    std::sync::Mutex::new((vec![], vec![]));

/// The input to send for one event, with "let go of everything" spelled out.
pub fn with_held(event: Input) -> Vec<Input> {
    let mut held = HELD.lock().unwrap_or_else(|p| p.into_inner());
    match event {
        Input::Button(button, down) => {
            held.0.retain(|b| *b != button);
            if down {
                held.0.push(button);
            }
            vec![event]
        }
        Input::KeyCode(code, down) => {
            held.1.retain(|c| *c != code);
            if down {
                held.1.push(code);
            }
            vec![event]
        }
        Input::Release => {
            let (buttons, keys) = std::mem::take(&mut *held);
            keys.into_iter()
                .rev()
                .map(|k| Input::KeyCode(k, false))
                .chain(buttons.into_iter().map(|b| Input::Button(b, false)))
                .collect()
        }
        other => vec![other],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_mouse_and_keyboard_input_is_checked_and_held_keys_are_let_go() {
        assert_eq!(
            input_event("moveTo", &json!({ "x": 1.5, "y": 0.25 })),
            Some(Input::MoveTo(1.0, 0.25))
        );
        assert_eq!(input_event("moveTo", &json!({ "x": "far" })), None);
        assert_eq!(
            input_event("keyCode", &json!({ "code": "NotAKey", "down": true })),
            None
        );
        assert_eq!(input_event("button", &json!({ "button": "left" })), None);
        // Hold Shift and the left button, press and release A, then let go of everything.
        let held: Vec<Input> = [
            json!({ "code": "ShiftLeft", "down": true }),
            json!({ "code": "KeyA", "down": true }),
            json!({ "code": "KeyA", "down": false }),
        ]
        .iter()
        .flat_map(|b| with_held(input_event("keyCode", b).unwrap()))
        .collect();
        assert_eq!(held.len(), 3);
        with_held(input_event("button", &json!({ "button": "left", "down": true })).unwrap());
        assert_eq!(
            with_held(Input::Release),
            [
                Input::KeyCode("ShiftLeft", false),
                Input::Button(Button::Left, false)
            ]
        );
        assert!(with_held(Input::Release).is_empty());
    }

    #[test]
    fn only_known_input_reaches_the_os() {
        assert_eq!(
            input_event("move", &json!({ "dx": 3.4, "dy": -99999 })),
            Some(Input::Move(3, -2000))
        );
        assert_eq!(
            input_event("key", &json!({ "key": "right" })),
            Some(Input::Key("right"))
        );
        assert_eq!(input_event("key", &json!({ "key": "alt+f4" })), None);
        assert_eq!(input_event("shell", &json!({})), None);
        assert_eq!(
            input_event("text", &json!({ "text": "hi\u{7}" })),
            Some(Input::Text("hi".into()))
        );
        assert_eq!(
            input_event("text", &json!({ "text": "x".repeat(501) })),
            None
        );
    }

    #[test]
    fn shared_folder_paths_stay_inside_the_folder() {
        let dir = tempfile::tempdir().unwrap();
        let shared = dir.path().join("shared");
        std::fs::create_dir_all(shared.join("sub")).unwrap();
        std::fs::write(shared.join("sub/a.txt"), "a").unwrap();
        std::fs::write(dir.path().join("secret.txt"), "s").unwrap();
        *SETTINGS.lock().unwrap() = Some(Settings {
            commands: vec![],
            folders: vec![shared.display().to_string()],
            ..Default::default()
        });
        assert!(resolve("f0", "sub/a.txt").is_ok());
        assert!(resolve("f0", "").is_ok());
        assert!(resolve("f0", "../secret.txt").is_err());
        assert!(resolve("f0", "/etc").is_err());
        assert!(resolve("f1", "").is_err());
        let names: Vec<String> = list(&resolve("f0", "").unwrap())
            .unwrap()
            .iter()
            .map(|e| e["name"].as_str().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["sub"]);
        assert!(validate(&Settings {
            commands: vec![CustomCommand {
                name: " ".into(),
                command: "x".into()
            }],
            folders: vec![],
            ..Default::default()
        })
        .is_err());
        assert!(validate(&Settings {
            commands: vec![],
            folders: vec!["relative".into()],
            ..Default::default()
        })
        .is_err());
    }
}

#[cfg(windows)]
mod sys {
    use super::{Button, Input};
    use serde_json::{json, Value};
    use windows::Win32::{
        Media::Audio::{
            eConsole, eRender, Endpoints::IAudioEndpointVolume, IMMDeviceEnumerator,
            MMDeviceEnumerator,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
        },
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

    fn endpoint<T>(
        f: impl FnOnce(&IAudioEndpointVolume) -> windows::core::Result<T>,
    ) -> Result<T, String> {
        // SAFETY: COM is initialized for this blocking thread and released after.
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let result = (|| {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
                let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
                let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
                f(&volume)
            })();
            if initialized {
                CoUninitialize();
            }
            result.map_err(|_| "This PC has no sound output to control".to_owned())
        }
    }
    pub async fn volume() -> Result<Value, String> {
        tokio::task::spawn_blocking(|| {
            endpoint(|v| unsafe {
                let level = v.GetMasterVolumeLevelScalar()?;
                let muted = v.GetMute()?.as_bool();
                Ok(json!({ "level": (level * 100.0).round() as u8, "muted": muted }))
            })
        })
        .await
        .map_err(|_| "Couldn't read the volume".to_owned())?
    }
    pub async fn set_volume(level: Option<u8>, muted: Option<bool>) -> Result<(), String> {
        tokio::task::spawn_blocking(move || {
            endpoint(|v| unsafe {
                if let Some(level) = level {
                    v.SetMasterVolumeLevelScalar(f32::from(level) / 100.0, std::ptr::null())?;
                }
                if let Some(muted) = muted {
                    v.SetMute(muted, std::ptr::null())?;
                }
                Ok(())
            })
        })
        .await
        .map_err(|_| "Couldn't change the volume".to_owned())?
    }

    fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
        INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data as u32,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }
    fn key(vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: scan,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }
    fn virtual_key(name: &str) -> u16 {
        match name {
            "enter" => VK_RETURN,
            "backspace" => VK_BACK,
            "delete" => VK_DELETE,
            "escape" => VK_ESCAPE,
            "tab" => VK_TAB,
            "space" => VK_SPACE,
            "left" => VK_LEFT,
            "right" => VK_RIGHT,
            "up" => VK_UP,
            "down" => VK_DOWN,
            "home" => VK_HOME,
            "end" => VK_END,
            "pageUp" => VK_PRIOR,
            "pageDown" => VK_NEXT,
            "f5" => VK_F5,
            "volumeMute" => VK_VOLUME_MUTE,
            _ => u16::from(b'B'),
        }
    }
    pub async fn input(event: Input) -> Result<(), String> {
        tokio::task::spawn_blocking(move || {
            let inputs: Vec<INPUT> = match event {
                Input::Move(dx, dy) => vec![mouse(MOUSEEVENTF_MOVE, dx, dy, 0)],
                Input::Scroll(dx, dy) => {
                    let mut v = vec![];
                    if dy != 0 {
                        v.push(mouse(MOUSEEVENTF_WHEEL, 0, 0, -dy * 4));
                    }
                    if dx != 0 {
                        v.push(mouse(MOUSEEVENTF_HWHEEL, 0, 0, dx * 4));
                    }
                    v
                }
                Input::Click(button, double) => {
                    let (down, up) = match button {
                        Button::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
                        Button::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
                        Button::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
                    };
                    let click = [mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)];
                    if double {
                        [click, click].concat()
                    } else {
                        click.to_vec()
                    }
                }
                Input::Text(text) => text
                    .encode_utf16()
                    .flat_map(|unit| {
                        [
                            key(0, unit, KEYEVENTF_UNICODE),
                            key(0, unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
                        ]
                    })
                    .collect(),
                Input::Key(name) => {
                    let vk = virtual_key(name);
                    vec![key(vk, 0, 0), key(vk, 0, KEYEVENTF_KEYUP)]
                }
                Input::Button(button, down) => vec![mouse(
                    match (button, down) {
                        (Button::Left, true) => MOUSEEVENTF_LEFTDOWN,
                        (Button::Left, false) => MOUSEEVENTF_LEFTUP,
                        (Button::Right, true) => MOUSEEVENTF_RIGHTDOWN,
                        (Button::Right, false) => MOUSEEVENTF_RIGHTUP,
                        (Button::Middle, true) => MOUSEEVENTF_MIDDLEDOWN,
                        (Button::Middle, false) => MOUSEEVENTF_MIDDLEUP,
                    },
                    0,
                    0,
                    0,
                )],
                Input::KeyCode(code, down) => {
                    let Some(&(_, vk, extended, _)) = crate::keymap::by_code(code) else {
                        return Ok(());
                    };
                    // SAFETY: plain Win32 call.
                    let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16;
                    let mut flags = if extended { KEYEVENTF_EXTENDEDKEY } else { 0 };
                    if !down {
                        flags |= KEYEVENTF_KEYUP;
                    }
                    vec![key(vk, scan, flags)]
                }
                // Absolute positions cover the primary screen as 0–65535.
                Input::MoveTo(x, y) => vec![mouse(
                    MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE,
                    (x * 65535.0).round() as i32,
                    (y * 65535.0).round() as i32,
                    0,
                )],
                Input::Release => vec![],
            };
            if inputs.is_empty() {
                return Ok(());
            }
            // SAFETY: a valid slice of INPUT structures with their size.
            let sent = unsafe {
                SendInput(
                    inputs.len() as u32,
                    inputs.as_ptr(),
                    std::mem::size_of::<INPUT>() as i32,
                )
            };
            (sent as usize == inputs.len())
                .then_some(())
                .ok_or_else(|| "This PC blocked the input".to_owned())
        })
        .await
        .map_err(|_| "This PC blocked the input".to_owned())?
    }

    async fn run(program: &str, args: &[&str]) -> Result<(), String> {
        let status = tokio::process::Command::new(program)
            .args(args)
            .kill_on_drop(true)
            .status()
            .await
            .map_err(|_| "That didn't run".to_owned())?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| "That didn't run".to_owned())
    }
    pub async fn sleep() -> Result<(), String> {
        run("rundll32.exe", &["powrprof.dll,SetSuspendState", "0,1,0"]).await
    }
    pub async fn shutdown() -> Result<(), String> {
        run("shutdown.exe", &["/s", "/t", "0"]).await
    }
    pub async fn shell(command: &str) -> Result<(), String> {
        tokio::time::timeout(
            std::time::Duration::from_secs(60),
            run("cmd.exe", &["/C", command]),
        )
        .await
        .map_err(|_| "It took too long".to_owned())?
    }
}

#[cfg(target_os = "linux")]
mod sys {
    use super::{Button, Input};
    use serde_json::{json, Value};
    use tokio::process::Command;

    async fn output(program: &str, args: &[&str], missing: &str) -> Result<String, String> {
        let output = tokio::time::timeout(
            std::time::Duration::from_secs(5),
            Command::new(program).args(args).kill_on_drop(true).output(),
        )
        .await
        .map_err(|_| "It took too long".to_owned())?
        .map_err(|_| missing.to_owned())?;
        if !output.status.success() {
            return Err(missing.to_owned());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
    const WPCTL: &str = "Install WirePlumber (wpctl) to control the volume";
    pub async fn volume() -> Result<Value, String> {
        // "Volume: 0.40 [MUTED]"
        let text = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"], WPCTL).await?;
        let level: f64 = text
            .split_whitespace()
            .nth(1)
            .and_then(|v| v.parse().ok())
            .ok_or(WPCTL)?;
        Ok(
            json!({ "level": (level * 100.0).round().min(100.0) as u8, "muted": text.contains("MUTED") }),
        )
    }
    pub async fn set_volume(level: Option<u8>, muted: Option<bool>) -> Result<(), String> {
        if let Some(level) = level {
            let value = format!("{:.2}", f64::from(level) / 100.0);
            output(
                "wpctl",
                &["set-volume", "@DEFAULT_AUDIO_SINK@", &value],
                WPCTL,
            )
            .await?;
        }
        if let Some(muted) = muted {
            output(
                "wpctl",
                &[
                    "set-mute",
                    "@DEFAULT_AUDIO_SINK@",
                    if muted { "1" } else { "0" },
                ],
                WPCTL,
            )
            .await?;
        }
        Ok(())
    }
    const XDOTOOL: &str = "Install xdotool to use the touchpad and keyboard";
    fn key_name(name: &str) -> &'static str {
        match name {
            "enter" => "Return",
            "backspace" => "BackSpace",
            "delete" => "Delete",
            "escape" => "Escape",
            "tab" => "Tab",
            "space" => "space",
            "left" => "Left",
            "right" => "Right",
            "up" => "Up",
            "down" => "Down",
            "home" => "Home",
            "end" => "End",
            "pageUp" => "Prior",
            "pageDown" => "Next",
            "f5" => "F5",
            "volumeMute" => "XF86AudioMute",
            _ => "b",
        }
    }
    pub async fn input(event: Input) -> Result<(), String> {
        let args: Vec<String> = match event {
            Input::Move(dx, dy) => vec![
                "mousemove_relative".into(),
                "--".into(),
                dx.to_string(),
                dy.to_string(),
            ],
            Input::Scroll(_, dy) if dy != 0 => {
                let button = if dy > 0 { "5" } else { "4" };
                let repeat = (dy.unsigned_abs() / 30).clamp(1, 10).to_string();
                vec!["click".into(), "--repeat".into(), repeat, button.into()]
            }
            Input::Scroll(..) => return Ok(()),
            Input::Click(button, double) => {
                let id = match button {
                    Button::Left => "1",
                    Button::Middle => "2",
                    Button::Right => "3",
                };
                vec![
                    "click".into(),
                    "--repeat".into(),
                    if double { "2" } else { "1" }.into(),
                    id.into(),
                ]
            }
            Input::Text(text) => vec!["type".into(), "--".into(), text],
            Input::Key(name) => vec!["key".into(), key_name(name).into()],
            Input::Button(button, down) => vec![
                if down { "mousedown" } else { "mouseup" }.into(),
                match button {
                    Button::Left => "1",
                    Button::Middle => "2",
                    Button::Right => "3",
                }
                .into(),
            ],
            Input::KeyCode(code, down) => {
                let Some(&(_, _, _, keysym)) = crate::keymap::by_code(code) else {
                    return Ok(());
                };
                vec![if down { "keydown" } else { "keyup" }.into(), keysym.into()]
            }
            Input::MoveTo(x, y) => {
                let (w, h) = crate::pen::screen().unwrap_or((1920, 1080));
                vec![
                    "mousemove".into(),
                    ((x * f64::from(w.saturating_sub(1))).round() as i64).to_string(),
                    ((y * f64::from(h.saturating_sub(1))).round() as i64).to_string(),
                ]
            }
            Input::Release => return Ok(()),
        };
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        output("xdotool", &args, XDOTOOL).await.map(|_| ())
    }
    pub async fn sleep() -> Result<(), String> {
        output(
            "systemctl",
            &["suspend"],
            "This computer can't sleep from here",
        )
        .await
        .map(|_| ())
    }
    pub async fn shutdown() -> Result<(), String> {
        output(
            "systemctl",
            &["poweroff"],
            "This computer can't shut down from here",
        )
        .await
        .map(|_| ())
    }
    pub async fn shell(command: &str) -> Result<(), String> {
        let status = tokio::time::timeout(
            std::time::Duration::from_secs(60),
            Command::new("sh")
                .args(["-c", command])
                .kill_on_drop(true)
                .status(),
        )
        .await
        .map_err(|_| "It took too long".to_owned())?
        .map_err(|_| "That didn't run".to_owned())?;
        status
            .success()
            .then_some(())
            .ok_or_else(|| "That didn't run".to_owned())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod sys {
    use super::Input;
    use serde_json::Value;
    const NO: &str = "This isn't supported on this system";
    pub async fn volume() -> Result<Value, String> {
        Err(NO.into())
    }
    pub async fn set_volume(_: Option<u8>, _: Option<bool>) -> Result<(), String> {
        Err(NO.into())
    }
    pub async fn input(_: Input) -> Result<(), String> {
        Err(NO.into())
    }
    pub async fn sleep() -> Result<(), String> {
        Err(NO.into())
    }
    pub async fn shutdown() -> Result<(), String> {
        Err(NO.into())
    }
    pub async fn shell(_: &str) -> Result<(), String> {
        Err(NO.into())
    }
}
