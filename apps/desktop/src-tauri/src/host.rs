// SPDX-License-Identifier: GPL-3.0-only
//! The desktop host's own integration: tray menu, notifications, window
//! lifecycle, OS file drops, deep links and opening received items. It holds
//! one engine subscription, so all of this works with no window open.
use crate::strings::text;
use oneconnect_core::{events, ChannelState, EngineEvent, Peer, Snapshot};
use oneconnect_daemon::Client;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem, Submenu},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager,
};
use tauri_plugin_notification::NotificationExt;

pub const MAIN: &str = "main";
const TRAY: &str = "main";
/// Launched at sign-in: tray only, no window and no webview.
pub const BACKGROUND_ARG: &str = "--background";
/// File-manager "Send to": the files follow, and the window asks which device.
pub const SEND_ARG: &str = "--send";
const SEND_LIMIT: usize = 32;
const DROP_LIMIT: usize = 8;
const DROP_LIFETIME: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Preferences {
    pub notifications: bool,
    /// Ctrl+Alt+V from any app sends the clipboard. Off by default: it takes
    /// a key combination away from every other app.
    pub global_shortcut: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            notifications: true,
            global_shortcut: false,
        }
    }
}

pub const SEND_CLIPBOARD_SHORTCUT: &str = "CommandOrControl+Alt+V";

/// Register or release the global Send clipboard shortcut.
pub fn apply_global_shortcut(app: &AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_global_shortcut::GlobalShortcutExt;
    let shortcuts = app.global_shortcut();
    let registered = shortcuts.is_registered(SEND_CLIPBOARD_SHORTCUT);
    if enabled && !registered {
        shortcuts
            .on_shortcut(SEND_CLIPBOARD_SHORTCUT, |app, _, event| {
                if event.state == tauri_plugin_global_shortcut::ShortcutState::Pressed {
                    let app = app.clone();
                    std::thread::spawn(move || send_clipboard_shortcut(&app));
                }
            })
            .map_err(|_| "Another app already uses Ctrl+Alt+V.".to_owned())?;
    } else if !enabled && registered {
        let _ = shortcuts.unregister(SEND_CLIPBOARD_SHORTCUT);
    }
    Ok(())
}

/// With one connected device, send to it; otherwise open the window to choose.
fn send_clipboard_shortcut(app: &AppHandle) {
    let online: Vec<Peer> = app
        .state::<HostState>()
        .snapshot()
        .map(|s| {
            s.peers
                .into_iter()
                .filter(|p| p.paired && p.online)
                .collect()
        })
        .unwrap_or_default();
    match online.as_slice() {
        [peer] => {
            let title = match crate::send_clipboard_now(app, &peer.id) {
                Ok(()) => text("notify.clipboardSent", &[("device", &peer.name)]),
                Err(error) => error,
            };
            let _ = app.notification().builder().title(title).show();
        }
        _ => show_main(app),
    }
}

pub struct HostState {
    path: PathBuf,
    pub preferences: Mutex<Preferences>,
    snapshot: Mutex<Option<Snapshot>>,
    drops: Mutex<VecDeque<(String, Instant, Vec<PathBuf>)>>,
    quitting: AtomicBool,
    /// False when no tray can show the icon (GNOME without AppIndicator).
    pub tray_visible: AtomicBool,
    background_noted: AtomicBool,
}
impl HostState {
    /// Returns the state and whether this is the first run on this account.
    pub fn load(storage: &Path) -> (Self, bool) {
        let path = storage.join("host.json");
        let stored = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Preferences>(&bytes).ok());
        let first_run = stored.is_none();
        let state = Self {
            path,
            preferences: Mutex::new(stored.unwrap_or_default()),
            snapshot: Mutex::new(None),
            drops: Mutex::new(VecDeque::new()),
            quitting: AtomicBool::new(false),
            tray_visible: AtomicBool::new(true),
            background_noted: AtomicBool::new(false),
        };
        if first_run {
            state.save();
        }
        (state, first_run)
    }
    pub fn save(&self) {
        if let Ok(preferences) = self.preferences.lock() {
            if let Ok(bytes) = serde_json::to_vec(&*preferences) {
                let temp = self.path.with_extension("json.tmp");
                if std::fs::write(&temp, bytes).is_ok() {
                    let _ = std::fs::rename(&temp, &self.path);
                }
            }
        }
    }
    pub fn snapshot(&self) -> Option<Snapshot> {
        self.snapshot.lock().ok().and_then(|s| s.clone())
    }
    pub fn quitting(&self) -> bool {
        self.quitting.load(Ordering::SeqCst)
    }
    /// Keep the OS's dropped paths here; the webview only ever sees an ID.
    pub fn remember_drop(&self, paths: Vec<PathBuf>) -> Option<String> {
        let mut drops = self.drops.lock().ok()?;
        drops.retain(|(_, at, _)| at.elapsed() < DROP_LIFETIME);
        while drops.len() >= DROP_LIMIT {
            drops.pop_front();
        }
        let id = uuid::Uuid::new_v4().to_string();
        drops.push_back((id.clone(), Instant::now(), paths));
        Some(id)
    }
    pub fn take_drop(&self, id: &str) -> Option<Vec<PathBuf>> {
        let mut drops = self.drops.lock().ok()?;
        let index = drops
            .iter()
            .position(|(known, at, _)| known == id && at.elapsed() < DROP_LIFETIME)?;
        drops.remove(index).map(|(_, _, paths)| paths)
    }
}

/// Shows the window, creating it (and its webview) if it was closed.
pub fn show_main(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(window) = handle.get_webview_window(MAIN) {
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
            return;
        }
        if let Some(config) = handle.config().app.windows.iter().find(|w| w.label == MAIN) {
            if let Ok(builder) = tauri::WebviewWindowBuilder::from_config(&handle, config) {
                let _ = builder.build();
            }
        }
    });
}

pub fn quit(app: &AppHandle) {
    app.state::<HostState>()
        .quitting
        .store(true, Ordering::SeqCst);
    app.exit(0);
}

/// `oneconnect://device/<id>`, `activity`, `settings` or `add`. Anything else is ignored.
pub fn navigation_target(url: &str) -> Option<String> {
    let rest = url.strip_prefix("oneconnect://")?.trim_end_matches('/');
    let mut parts = rest.split('/');
    let kind = parts.next()?;
    let id = parts.next();
    if parts.next().is_some() {
        return None;
    }
    let valid_id = |id: &str| {
        (1..=128).contains(&id.len())
            && id
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    };
    match (kind, id) {
        ("activity" | "settings" | "add", None) => Some(kind.to_owned()),
        ("device" | "pairing", Some(id)) if valid_id(id) => Some(format!("{kind}/{id}")),
        _ => None,
    }
}

/// Regular files named after `--send`, at most 32; anything else is ignored.
pub fn files_to_send(args: &[String]) -> Vec<PathBuf> {
    let Some(start) = args.iter().position(|arg| arg == SEND_ARG) else {
        return vec![];
    };
    args[start + 1..]
        .iter()
        .map(PathBuf::from)
        .filter(|path| path.is_file())
        .take(SEND_LIMIT)
        .collect()
}

pub fn handle_args(app: &AppHandle, args: &[String]) {
    let target = args.iter().find_map(|arg| navigation_target(arg));
    let files = files_to_send(args);
    if args.iter().any(|arg| arg == BACKGROUND_ARG) && target.is_none() && files.is_empty() {
        return;
    }
    show_main(app);
    if let Some(target) = target {
        navigate(app, target);
    }
    if !files.is_empty() {
        let count = files.len();
        if let Some(id) = app.state::<HostState>().remember_drop(files) {
            emit_when_ready(
                app,
                "oneconnect://drop",
                json!({ "type": "pick", "id": id, "count": count }),
            );
        }
    }
}

/// Show the window on a screen named by [`navigation_target`]; empty keeps the current one.
pub fn open_target(app: &AppHandle, target: &str) {
    show_main(app);
    if !target.is_empty() {
        navigate(app, target.to_owned());
    }
}

/// Whether a tray can show OneConnect's icon. Linux trays are StatusNotifierItem
/// hosts; GNOME has none unless the AppIndicator extension is installed.
#[cfg(target_os = "linux")]
pub fn tray_host_available() -> bool {
    let Ok(connection) = zbus::blocking::Connection::session() else {
        return false;
    };
    let Ok(bus) = zbus::blocking::fdo::DBusProxy::new(&connection) else {
        return false;
    };
    zbus::names::BusName::try_from("org.kde.StatusNotifierWatcher")
        .ok()
        .and_then(|name| bus.name_has_owner(name).ok())
        .unwrap_or(false)
}
#[cfg(not(target_os = "linux"))]
pub fn tray_host_available() -> bool {
    true
}

/// With no tray to show it is still running, say so once when the window
/// closes. The launcher opens it again; Settings offers Quit.
pub fn window_closed(app: &AppHandle) {
    let state = app.state::<HostState>();
    if state.quitting()
        || state.tray_visible.load(Ordering::SeqCst)
        || state.background_noted.swap(true, Ordering::SeqCst)
    {
        return;
    }
    crate::notify::show(
        app,
        Note {
            title: text("notify.background", &[]),
            body: Some(text("notify.backgroundBody", &[])),
            target: String::new(),
            buttons: vec![],
        },
    );
}

fn navigate(app: &AppHandle, target: String) {
    emit_when_ready(app, "oneconnect://navigate", json!(target));
}

/// A newly created webview needs a moment before it listens.
fn emit_when_ready(app: &AppHandle, event: &'static str, payload: Value) {
    let handle = app.clone();
    std::thread::spawn(move || {
        for attempt in 0..20 {
            if handle.get_webview_window(MAIN).is_some() {
                if attempt > 0 {
                    std::thread::sleep(Duration::from_millis(600));
                }
                let _ = handle.emit_to(MAIN, event, payload.clone());
                return;
            }
            std::thread::sleep(Duration::from_millis(150));
        }
    });
}

/// Follow engine state for the tray and notifications, for the app's
/// lifetime. When the service is missing, `start_service` launches it.
pub fn watch(
    app: AppHandle,
    storage: PathBuf,
    start_service: impl Fn(&AppHandle) + Send + 'static,
) {
    std::thread::spawn(move || {
        let mut delay = Duration::from_millis(500);
        while !app.state::<HostState>().quitting() {
            let result = Client::subscribe(&storage, |frame| {
                delay = Duration::from_millis(500);
                accept(&app, frame);
                !app.state::<HostState>().quitting()
            });
            if result.is_err() {
                start_service(&app);
            }
            std::thread::sleep(delay);
            delay = (delay * 2).min(Duration::from_secs(10));
        }
    });
}

fn accept(app: &AppHandle, frame: Value) {
    let state = app.state::<HostState>();
    let mut tray_changed = false;
    let mut notes = vec![];
    {
        let Ok(mut current) = state.snapshot.lock() else {
            return;
        };
        match frame["type"].as_str() {
            Some("snapshot") => {
                if let Ok(snapshot) = serde_json::from_value::<Snapshot>(frame["snapshot"].clone())
                {
                    *current = Some(snapshot);
                    tray_changed = true;
                }
            }
            Some("events") => {
                let Ok(list) = serde_json::from_value::<Vec<EngineEvent>>(frame["events"].clone())
                else {
                    return;
                };
                if let Some(snapshot) = current.as_mut() {
                    notes = notifications_in_use(snapshot, &list, in_use());
                    tray_changed = list.iter().any(|event| {
                        matches!(
                            event,
                            EngineEvent::Peer { .. } | EngineEvent::PeerRemoved { .. }
                        )
                    });
                    events::apply(snapshot, &list);
                }
            }
            _ => {}
        }
    }
    if tray_changed {
        refresh_tray(app);
    }
    let enabled = state
        .preferences
        .lock()
        .map(|p| p.notifications)
        .unwrap_or(true);
    // While the window is in front, the app itself shows and announces arrivals.
    let focused = app
        .get_webview_window(MAIN)
        .and_then(|window| window.is_focused().ok())
        .unwrap_or(false);
    if enabled && !focused {
        for note in notes {
            crate::notify::show(app, note);
        }
    }
}

fn peer_name(snapshot: &Snapshot, id: &str) -> String {
    snapshot
        .peers
        .iter()
        .find(|peer| peer.id == id)
        .map_or_else(
            || text("device.fallbackName", &[]),
            |peer| peer.name.clone(),
        )
}

fn short(value: &str, limit: usize) -> String {
    let mut out: String = value.chars().take(limit).collect();
    if value.chars().count() > limit {
        out.push('…');
    }
    out
}

/// One notification: what it says, the screen a click opens (a
/// [`navigation_target`]) and its buttons as (label, action).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub title: String,
    pub body: Option<String>,
    pub target: String,
    pub buttons: Vec<(String, String)>,
}

/// Below this a device opted in to the low-battery automation is announced.
const LOW_BATTERY: u8 = 15;
/// The level when this update takes an opted-in, discharging device below
/// [`LOW_BATTERY`]; announced once per drop, not on every reading.
fn low_battery_now(before: &Snapshot, peer: &Peer) -> Option<u8> {
    let now = peer
        .battery
        .as_ref()
        .filter(|b| !b.charging && b.level < LOW_BATTERY)?;
    let was_low = before
        .peers
        .iter()
        .find(|p| p.id == peer.id)
        .and_then(|p| p.battery.as_ref())
        .is_some_and(|b| !b.charging && b.level < LOW_BATTERY);
    (peer.permissions.alert_low_battery && !was_low).then_some(now.level)
}

/// The person used this PC within this long: phone notifications routed
/// "only while I'm using this PC" still pop up here.
const IN_USE: Duration = Duration::from_secs(5 * 60);

/// Whether someone is using this PC now; unknown counts as yes.
fn in_use() -> bool {
    idle().is_none_or(|idle| idle < IN_USE)
}

#[cfg(windows)]
fn idle() -> Option<Duration> {
    use windows_sys::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut info = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    // SAFETY: a valid structure with its size set.
    if unsafe { GetLastInputInfo(&mut info) } == 0 {
        return None;
    }
    // SAFETY: plain Win32 call; both are milliseconds on the same wrapping clock.
    let now = unsafe { GetTickCount() };
    Some(Duration::from_millis(u64::from(
        now.wrapping_sub(info.dwTime),
    )))
}

/// GNOME's idle monitor; other desktops don't say, so they count as in use.
#[cfg(target_os = "linux")]
fn idle() -> Option<Duration> {
    let connection = zbus::blocking::Connection::session().ok()?;
    let reply = connection
        .call_method(
            Some("org.gnome.Mutter.IdleMonitor"),
            "/org/gnome/Mutter/IdleMonitor/Core",
            Some("org.gnome.Mutter.IdleMonitor"),
            "GetIdletime",
            &(),
        )
        .ok()?;
    reply
        .body()
        .deserialize::<u64>()
        .ok()
        .map(Duration::from_millis)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn idle() -> Option<Duration> {
    None
}

/// What a batch of events means for someone away from the window (tests; the
/// host calls [notifications_in_use]).
#[cfg(test)]
pub fn notifications(before: &Snapshot, list: &[EngineEvent]) -> Vec<Note> {
    notifications_in_use(before, list, true)
}

/// As [notifications], knowing whether someone is using this PC now: phones
/// set to notify only the PC in use stay quiet here while it sits idle.
pub fn notifications_in_use(before: &Snapshot, list: &[EngineEvent], in_use: bool) -> Vec<Note> {
    let mut notes = vec![];
    // Focus sync: a phone this PC follows is in Do Not Disturb.
    let mut after = before.clone();
    events::apply(&mut after, list);
    if after.follows_focus() {
        return notes;
    }
    for event in list {
        match event {
            EngineEvent::Peer { peer } if low_battery_now(before, peer).is_some() => {
                let level = low_battery_now(before, peer)
                    .unwrap_or_default()
                    .to_string();
                notes.push(Note {
                    title: text(
                        "notify.lowBattery",
                        &[("device", &peer.name), ("level", &level)],
                    ),
                    body: None,
                    target: format!("device/{}", peer.id),
                    buttons: vec![],
                });
            }
            EngineEvent::Message { message }
                if message.direction == "receive"
                    && !message.kind.starts_with("clipboard")
                    && !before.messages.iter().any(|m| m.id == message.id) =>
            {
                let device = peer_name(before, &message.peer_id);
                let link = message.kind == "link";
                let shown = if link {
                    link_host(&message.text)
                } else {
                    short(&message.text, 120)
                };
                let key = if link { "notify.link" } else { "notify.text" };
                notes.push(Note {
                    title: text(key, &[("device", &device), ("text", &shown)]),
                    body: None,
                    target: format!("device/{}", message.peer_id),
                    buttons: if link {
                        vec![(text("notify.openLink", &[]), format!("link:{}", message.id))]
                    } else {
                        vec![]
                    },
                });
            }
            EngineEvent::Transfer { transfer }
                if transfer.direction == "receive"
                    && transfer.status == "complete"
                    // A folder notifies once, for itself, not for each file.
                    && transfer.folder.as_ref().is_none_or(|f| *f == transfer.id)
                    && !before
                        .transfers
                        .iter()
                        .any(|t| t.id == transfer.id && t.status == "complete") =>
            {
                let device = peer_name(before, &transfer.peer_id);
                notes.push(Note {
                    title: text(
                        "notify.file",
                        &[("file", &transfer.file_name), ("device", &device)],
                    ),
                    body: None,
                    target: format!("device/{}", transfer.peer_id),
                    buttons: vec![],
                });
            }
            EngineEvent::FileOffer { offer }
                if !before.file_offers.iter().any(|o| o.id == offer.id) =>
            {
                let device = peer_name(before, &offer.peer_id);
                notes.push(Note {
                    title: text(
                        "notify.offer",
                        &[("device", &device), ("file", &offer.file_name)],
                    ),
                    body: Some(text("notify.offerBody", &[])),
                    target: format!("device/{}", offer.peer_id),
                    buttons: vec![
                        (text("notify.accept", &[]), format!("accept:{}", offer.id)),
                        (text("notify.decline", &[]), format!("decline:{}", offer.id)),
                    ],
                });
            }
            EngineEvent::Action { action }
                if action.incoming
                    && action.kind == "ring"
                    && !before.actions.iter().any(|a| a.id == action.id) =>
            {
                let device = peer_name(before, &action.peer_id);
                notes.push(Note {
                    title: text("notify.ringing", &[("device", &device)]),
                    body: Some(text("notify.ringingBody", &[("device", &device)])),
                    target: format!("device/{}", action.peer_id),
                    buttons: vec![(
                        text("notify.stop", &[]),
                        format!("stopring:{}", action.peer_id),
                    )],
                });
            }
            EngineEvent::Channel { state } if state.channel == "notifications" => {
                let routed_away = !in_use
                    && before
                        .peers
                        .iter()
                        .any(|p| p.id == state.peer_id && p.permissions.notes_when_active);
                if routed_away {
                    continue;
                }
                let old = before.channels.iter().find(|s| s.id == state.id);
                notes.extend(phone_note(state, old, &peer_name(before, &state.peer_id)));
            }
            EngineEvent::PairingRequest { request }
                if !before.pairing_requests.iter().any(|r| r.id == request.id) =>
            {
                let body = if request.from_code {
                    "notify.pairingScannedBody"
                } else {
                    "notify.pairingBody"
                };
                notes.push(Note {
                    title: text("notify.pairing", &[("device", &request.peer_name)]),
                    body: Some(text(body, &[])),
                    target: format!("pairing/{}", request.id),
                    buttons: vec![],
                });
            }
            _ => {}
        }
    }
    notes
}

/// A phone notification worth telling someone about: a new one, a call
/// that starts ringing (not each update while it rings or once answered), or
/// a conversation with a new message since the last look.
fn phone_note(state: &ChannelState, old: Option<&ChannelState>, device: &str) -> Option<Note> {
    let body = &state.body;
    let field = |name: &str| body[name].as_str().unwrap_or_default().to_owned();
    let first = |names: &[&str]| {
        names
            .iter()
            .map(|n| field(n))
            .find(|v| !v.is_empty())
            .unwrap_or_default()
    };
    let target = format!("device/{}", state.peer_id);
    let source = text(
        "notify.phoneNote",
        &[("app", &field("appName")), ("device", device)],
    );
    match body["kind"].as_str() {
        Some("call") => {
            if old.is_some() || body["callType"] == "ongoing" {
                return None;
            }
            let caller = match first(&["person", "title"]) {
                c if c.is_empty() => text("notify.unknownCaller", &[]),
                c => c,
            };
            Some(Note {
                title: text("notify.call", &[("caller", &short(&caller, 120))]),
                body: Some(text("notify.callBody", &[("device", device)])),
                target,
                buttons: vec![],
            })
        }
        Some("message") => {
            let last =
                |b: &serde_json::Value| b["messages"].as_array().and_then(|m| m.last()).cloned();
            let newest = last(body);
            if old.is_some_and(|o| last(&o.body) == newest && o.body["text"] == body["text"]) {
                return None;
            }
            let said = newest
                .as_ref()
                .map(|m| {
                    let words = m["text"].as_str().unwrap_or_default();
                    match m["from"].as_str() {
                        Some(from) if body["group"] == true => format!("{from}: {words}"),
                        _ => words.to_owned(),
                    }
                })
                .unwrap_or_else(|| field("text"));
            let said = short(&said, 200);
            Some(Note {
                title: short(&first(&["conversation", "person", "title", "appName"]), 120),
                body: Some(if said.is_empty() {
                    source
                } else {
                    format!("{said}\n{source}")
                }),
                target,
                buttons: vec![],
            })
        }
        _ => {
            if old.is_some() {
                return None;
            }
            let (title, app) = (field("title"), field("appName"));
            let said = short(&field("text"), 200);
            Some(Note {
                title: if title.is_empty() {
                    app
                } else {
                    short(&title, 120)
                },
                body: Some(if said.is_empty() {
                    source
                } else {
                    format!("{said}\n{source}")
                }),
                target,
                buttons: vec![],
            })
        }
    }
}

/// "example.com" from a link: enough to recognise it, without the full path.
fn link_host(link: &str) -> String {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    short(rest.split(['/', '?', '#']).next().unwrap_or(rest), 80)
}

fn status(peer: &Peer) -> String {
    let presence = if peer.online {
        text("status.connected", &[])
    } else {
        text("status.offline", &[])
    };
    match &peer.battery {
        Some(battery) if peer.online => format!("{presence} · {}%", battery.level),
        _ => presence,
    }
}

fn build_menu(app: &AppHandle, snapshot: Option<&Snapshot>) -> tauri::Result<Menu<tauri::Wry>> {
    let menu = Menu::new(app)?;
    let peers: Vec<&Peer> = snapshot
        .map(|s| s.peers.iter().filter(|p| p.paired).collect())
        .unwrap_or_default();
    if peers.is_empty() {
        menu.append(&MenuItem::with_id(
            app,
            "none",
            text("tray.noDevices", &[]),
            false,
            None::<&str>,
        )?)?;
    }
    for peer in peers {
        let online = peer.online;
        let submenu = Submenu::with_items(
            app,
            format!("{} · {}", peer.name, status(peer)),
            true,
            &[
                &MenuItem::with_id(
                    app,
                    format!("files:{}", peer.id),
                    text("tray.sendFiles", &[]),
                    true,
                    None::<&str>,
                )?,
                &MenuItem::with_id(
                    app,
                    format!("clipboard:{}", peer.id),
                    text("action.sendClipboard", &[]),
                    online,
                    None::<&str>,
                )?,
                &MenuItem::with_id(
                    app,
                    format!("ring:{}", peer.id),
                    text("action.ring", &[]),
                    // Only a device that can ring and allows this PC to ring it.
                    online
                        && peer
                            .capabilities
                            .as_ref()
                            .is_some_and(|c| c.contains_key("ring"))
                        && peer
                            .grants_from_peer
                            .as_ref()
                            .is_some_and(|g| g.iter().any(|f| f == "ring")),
                    None::<&str>,
                )?,
                &MenuItem::with_id(
                    app,
                    format!("open:{}", peer.id),
                    text("action.open", &[]),
                    true,
                    None::<&str>,
                )?,
            ],
        )?;
        menu.append(&submenu)?;
    }
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    menu.append(&MenuItem::with_id(
        app,
        "show",
        text("tray.open", &[]),
        true,
        None::<&str>,
    )?)?;
    menu.append(&MenuItem::with_id(
        app,
        "quit",
        text("tray.quit", &[]),
        true,
        None::<&str>,
    )?)?;
    Ok(menu)
}

pub fn create_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app, None)?;
    let mut builder = TrayIconBuilder::with_id(TRAY)
        .tooltip(text("app.name", &[]))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| menu_action(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

fn refresh_tray(app: &AppHandle) {
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let snapshot = handle.state::<HostState>().snapshot();
        if let (Some(tray), Ok(menu)) = (
            handle.tray_by_id(TRAY),
            build_menu(&handle, snapshot.as_ref()),
        ) {
            let _ = tray.set_menu(Some(menu));
        }
    });
}

fn menu_action(app: &AppHandle, id: &str) {
    match id.split_once(':') {
        Some(("files", peer)) => {
            let (app, peer) = (app.clone(), peer.to_owned());
            std::thread::spawn(move || {
                let _ = crate::pick_and_send(&app, &peer, false);
            });
        }
        Some(("clipboard", peer)) => {
            let (app, peer) = (app.clone(), peer.to_owned());
            std::thread::spawn(move || {
                let _ = crate::send_clipboard_now(&app, &peer);
            });
        }
        Some(("ring", peer)) => {
            let request =
                json!({"action":"request_action","peerId":peer,"kind":"ring","active":true});
            let app = app.clone();
            std::thread::spawn(move || {
                let _ = app.state::<crate::ServiceState>().pool.request(request);
            });
        }
        Some(("open", peer)) => {
            if navigation_target(&format!("oneconnect://device/{peer}")).is_some() {
                show_main(app);
                navigate(app, format!("device/{peer}"));
            }
        }
        _ if id == "show" => show_main(app),
        _ if id == "quit" => quit(app),
        _ => {}
    }
}

/// Converts the OS drop position to the webview's CSS pixels.
pub fn drop_payload(kind: &str, position: Option<(f64, f64)>, extra: Value) -> Value {
    let mut payload = json!({ "type": kind });
    if let Some((x, y)) = position {
        payload["x"] = json!(x);
        payload["y"] = json!(y);
    }
    if let (Some(target), Value::Object(fields)) = (payload.as_object_mut(), extra) {
        target.extend(fields);
    }
    payload
}

/// Received files that would run code are shown in their folder, never opened.
pub fn runs_code(path: &Path) -> bool {
    const RISKY: [&str; 24] = [
        "exe", "com", "bat", "cmd", "msi", "msix", "appx", "ps1", "psm1", "vbs", "vbe", "js",
        "jse", "wsf", "wsh", "scr", "pif", "lnk", "reg", "jar", "sh", "appimage", "desktop", "run",
    ];
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| RISKY.contains(&e.to_ascii_lowercase().as_str()))
}

/// A link that arrived as a message: http or https, one token, nothing else.
pub fn openable_link(link: &str) -> Option<&str> {
    let link = link.trim();
    let lower = link.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))?;
    (!rest.is_empty()
        && !link.chars().any(|c| c.is_whitespace() || c.is_control())
        && link.len() <= 4096)
        .then_some(link)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkReport {
    network_profile: Option<&'static str>,
    firewall_rule: Option<bool>,
    tailscale: bool,
}

/// Facts for Connection help: Windows network type and firewall rule, and Tailscale.
pub fn network_report() -> NetworkReport {
    let tailscale = if_addrs::get_if_addrs().is_ok_and(|interfaces| {
        interfaces.iter().any(|interface| match interface.addr {
            if_addrs::IfAddr::V4(ref v4) => {
                let [a, b, ..] = v4.ip.octets();
                a == 100 && (64..128).contains(&b)
            }
            _ => false,
        })
    });
    #[cfg(windows)]
    {
        let profile = hidden_command("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "(Get-NetConnectionProfile).NetworkCategory",
            ])
            .output()
            .ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).to_ascii_lowercase());
        let network_profile = profile.and_then(|text| {
            if text.contains("public") {
                Some("public")
            } else if text.contains("private") {
                Some("private")
            } else if text.contains("domain") {
                Some("domain")
            } else {
                None
            }
        });
        let firewall_rule = hidden_command("netsh.exe")
            .args(["advfirewall", "firewall", "show", "rule", "name=OneConnect"])
            .output()
            .ok()
            .map(|out| out.status.success());
        NetworkReport {
            network_profile,
            firewall_rule,
            tailscale,
        }
    }
    #[cfg(not(windows))]
    NetworkReport {
        network_profile: None,
        firewall_rule: None,
        tailscale,
    }
}

#[cfg(windows)]
fn hidden_command(program: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(program);
    command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deep_links_accept_only_known_screens_and_plain_ids() {
        assert_eq!(
            navigation_target("oneconnect://activity"),
            Some("activity".into())
        );
        assert_eq!(
            navigation_target("oneconnect://settings/"),
            Some("settings".into())
        );
        assert_eq!(
            navigation_target("oneconnect://device/abc-123"),
            Some("device/abc-123".into())
        );
        assert_eq!(navigation_target("oneconnect://device/../x"), None);
        assert_eq!(navigation_target("oneconnect://device/a/b"), None);
        assert_eq!(navigation_target("oneconnect://shell/rm"), None);
        assert_eq!(navigation_target("https://activity"), None);
        assert_eq!(navigation_target("oneconnect://activity/extra"), None);
    }

    #[test]
    fn send_to_takes_only_existing_files_after_the_flag() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("report.pdf");
        std::fs::write(&file, b"x").unwrap();
        let args = |rest: &[&str]| -> Vec<String> {
            ["oneconnect-desktop"]
                .iter()
                .chain(rest)
                .map(|s| s.to_string())
                .collect()
        };
        let path = file.to_string_lossy().to_string();
        assert_eq!(files_to_send(&args(&[SEND_ARG, &path])), vec![file.clone()]);
        let folder = dir.path().to_string_lossy().to_string();
        assert!(files_to_send(&args(&[SEND_ARG, &folder, "missing.txt"])).is_empty());
        assert!(files_to_send(&args(&[&path])).is_empty());
    }

    #[test]
    fn only_web_links_from_messages_open() {
        assert_eq!(
            openable_link(" https://example.com/a "),
            Some("https://example.com/a")
        );
        assert!(openable_link("http://example.com").is_some());
        assert!(openable_link("file:///etc/passwd").is_none());
        assert!(openable_link("javascript:alert(1)").is_none());
        assert!(openable_link("https://a.com b").is_none());
        assert!(openable_link("https://").is_none());
    }

    #[test]
    fn received_programs_are_never_opened() {
        assert!(runs_code(Path::new("setup.EXE")));
        assert!(runs_code(Path::new("run.ps1")));
        assert!(!runs_code(Path::new("photo.jpg")));
        assert!(!runs_code(Path::new("README")));
    }

    #[test]
    fn a_low_battery_is_announced_once_per_drop_for_devices_that_asked() {
        let snapshot = |level: u8, charging: bool, alert: bool| -> Snapshot {
            serde_json::from_value(json!({
                "localDevice": {"id":"me","name":"PC","platform":"windows","deviceType":"desktop","port":45454},
                "peers": [{"id":"p","name":"Pixel 9","platform":"android","address":"","paired":true,"online":true,"lastSeen":0,
                    "permissions":{"alertLowBattery":alert},"battery":{"level":level,"charging":charging,"updatedAt":1}}],
                "pairingRequests": [], "transfers": [], "messages": [], "discoveryRunning": true, "receiveDirectory": ""
            }))
            .unwrap()
        };
        let notes = |before: Snapshot, after: Snapshot| {
            notifications(&before, &events::diff(&before, &after))
        };
        let dropped = notes(snapshot(20, false, true), snapshot(14, false, true));
        assert_eq!(dropped.len(), 1);
        assert_eq!(dropped[0].title, "Pixel 9 battery is low: 14%");
        assert_eq!(dropped[0].target, "device/p");
        assert!(notes(snapshot(14, false, true), snapshot(12, false, true)).is_empty());
        assert!(notes(snapshot(20, false, true), snapshot(14, true, true)).is_empty());
        assert!(notes(snapshot(20, false, false), snapshot(14, false, false)).is_empty());
    }

    #[test]
    fn a_followed_phone_in_do_not_disturb_pauses_notifications() {
        let before = |follow: bool, dnd: bool| -> Snapshot {
            serde_json::from_value(json!({
                "localDevice": {"id":"me","name":"PC","platform":"windows","deviceType":"desktop","port":45454},
                "peers": [{"id":"p","name":"Pixel 9","platform":"android","address":"","paired":true,"online":true,"lastSeen":0,"permissions":{"followFocus":follow}}],
                "statuses": [{"peerId":"p","status":{"dnd":dnd},"updatedAt":1}],
                "pairingRequests": [], "transfers": [], "messages": [], "discoveryRunning": true, "receiveDirectory": ""
            }))
            .unwrap()
        };
        let text: EngineEvent = serde_json::from_value(json!({"type":"message","message":{"id":"m","peerId":"p","text":"hi","kind":"text","receivedAt":1,"direction":"receive"}})).unwrap();
        assert!(notifications(&before(true, true), std::slice::from_ref(&text)).is_empty());
        assert_eq!(
            notifications(&before(false, true), std::slice::from_ref(&text)).len(),
            1
        );
        assert_eq!(
            notifications(&before(true, false), std::slice::from_ref(&text)).len(),
            1
        );
    }

    #[test]
    fn notifies_new_arrivals_once_and_never_clipboard_syncs() {
        let mut before: Snapshot = serde_json::from_value(json!({
            "localDevice": {"id":"me","name":"PC","platform":"windows","deviceType":"desktop","port":45454},
            "peers": [{"id":"p","name":"Pixel 9","platform":"android","address":"","paired":true,"online":true,"lastSeen":0}],
            "pairingRequests": [], "transfers": [], "messages": [], "discoveryRunning": true, "receiveDirectory": ""
        }))
        .unwrap();
        let message = |id: &str, kind: &str, text: &str| -> EngineEvent {
            serde_json::from_value(json!({"type":"message","message":{"id":id,"peerId":"p","text":text,"kind":kind,"receivedAt":1,"direction":"receive"}})).unwrap()
        };
        let list = vec![
            message("1", "text", "Meeting moved to 4"),
            message("2", "link", "https://example.com/recipe?x=1"),
            message("3", "clipboardSync", "secret"),
        ];
        let notes = notifications(&before, &list);
        assert_eq!(
            notes
                .iter()
                .map(|note| note.title.as_str())
                .collect::<Vec<_>>(),
            [
                "Pixel 9: Meeting moved to 4",
                "Pixel 9 sent a link: example.com"
            ]
        );
        events::apply(&mut before, &list);
        assert!(notifications(&before, &list).is_empty());
        let done: EngineEvent = serde_json::from_value(json!({"type":"transfer","transfer":{"id":"t","peerId":"p","fileName":"report.pdf","totalBytes":1,"transferredBytes":1,"direction":"receive","status":"complete","error":null}})).unwrap();
        assert_eq!(
            notifications(&before, &[done])[0].title,
            "report.pdf from Pixel 9"
        );
        assert_eq!(notes[0].target, "device/p");
        assert!(notes[0].buttons.is_empty());
        assert_eq!(
            notes[1].buttons,
            [("Open link".to_owned(), "link:2".to_owned())]
        );
    }

    #[test]
    fn offers_get_accept_and_decline_and_requests_open_their_pairing_screen() {
        let before: Snapshot = serde_json::from_value(json!({
            "localDevice": {"id":"me","name":"PC","platform":"windows","deviceType":"desktop","port":45454},
            "peers": [{"id":"p","name":"Pixel 9","platform":"android","address":"","paired":true,"online":true,"lastSeen":0}],
            "pairingRequests": [], "transfers": [], "messages": [], "discoveryRunning": true, "receiveDirectory": ""
        }))
        .unwrap();
        let list: Vec<EngineEvent> = serde_json::from_value(json!([
            {"type":"fileOffer","offer":{"id":"o1","peerId":"p","fileName":"report.pdf","size":2,"offeredAt":1}},
            {"type":"pairingRequest","request":{"id":"r1","peerId":"x","peerName":"Tablet","verificationCode":"1","approvedLocally":false,"fromCode":true}}
        ]))
        .unwrap();
        let notes = notifications(&before, &list);
        assert_eq!(notes[0].target, "device/p");
        assert_eq!(
            notes[0].buttons,
            [
                ("Accept".to_owned(), "accept:o1".to_owned()),
                ("Decline".to_owned(), "decline:o1".to_owned())
            ]
        );
        assert_eq!(notes[1].target, "pairing/r1");
        assert_eq!(
            notes[1].body.as_deref(),
            Some("It scanned your code. Open OneConnect to add it.")
        );
        let ring: EngineEvent = serde_json::from_value(json!({"type":"action","action":{"id":"in:p:ring","peerId":"p","kind":"ring","incoming":true,"since":1}})).unwrap();
        let rang = notifications(&before, &[ring]);
        assert_eq!(rang[0].title, "Pixel 9 is ringing this device");
        let note: EngineEvent = serde_json::from_value(json!({"type":"channel","state":{"id":"p/notifications/n1","peerId":"p","channel":"notifications","key":"n1","body":{"title":"Sam","appName":"Chat","text":"Lunch?"},"updatedAt":1}})).unwrap();
        let shown = notifications(&before, std::slice::from_ref(&note));
        assert_eq!(shown[0].title, "Sam");
        assert_eq!(
            shown[0].body.as_deref(),
            Some(
                "Lunch?
Chat on Pixel 9"
            )
        );
        // A call notifies once as it starts ringing; a conversation each time a message arrives in it.
        let call = |key: &str, kind: &str| -> EngineEvent {
            serde_json::from_value(json!({"type":"channel","state":{"id":format!("p/notifications/{key}"),"peerId":"p","channel":"notifications","key":key,"body":{"title":"+44 7700 900123","person":"Mum","appName":"Phone","text":"Incoming call","kind":"call","callType":kind},"updatedAt":1}})).unwrap()
        };
        let rings = notifications(&before, &[call("c1", "incoming")]);
        assert_eq!(rings[0].title, "Mum is calling");
        assert_eq!(rings[0].body.as_deref(), Some("On Pixel 9"));
        assert!(notifications(&before, &[call("c2", "ongoing")]).is_empty());
        let mut ringing = before.clone();
        events::apply(&mut ringing, &[call("c1", "incoming")]);
        assert!(notifications(&ringing, &[call("c1", "incoming")]).is_empty());
        let chat = |said: &str| -> EngineEvent {
            serde_json::from_value(json!({"type":"channel","state":{"id":"p/notifications/m1","peerId":"p","channel":"notifications","key":"m1","body":{"title":"Climbing","appName":"Messages","text":said,"kind":"message","conversation":"Climbing","group":true,"messages":[{"from":"Sam","text":said,"time":1}]},"updatedAt":1}})).unwrap()
        };
        let first = notifications(&before, &[chat("Saturday?")]);
        assert_eq!(first[0].title, "Climbing");
        assert_eq!(
            first[0].body.as_deref(),
            Some("Sam: Saturday?\nMessages on Pixel 9")
        );
        let mut seen = before.clone();
        events::apply(&mut seen, &[chat("Saturday?")]);
        assert!(notifications(&seen, &[chat("Saturday?")]).is_empty());
        assert_eq!(notifications(&seen, &[chat("Or Sunday")]).len(), 1);
        // Routed to the PC in use: an idle PC stays quiet for that phone only.
        let mut routed = before.clone();
        routed.peers[0].permissions.notes_when_active = true;
        assert!(notifications_in_use(&routed, std::slice::from_ref(&note), false).is_empty());
        assert_eq!(
            notifications_in_use(&routed, std::slice::from_ref(&note), true).len(),
            1
        );
        assert_eq!(
            notifications_in_use(&before, std::slice::from_ref(&note), false).len(),
            1
        );
        // Volume and other channel state never notify.
        let volume: EngineEvent = serde_json::from_value(json!({"type":"channel","state":{"id":"p/volume/output","peerId":"p","channel":"volume","key":"output","body":{"level":3},"updatedAt":1}})).unwrap();
        assert!(notifications(&before, &[volume]).is_empty());
        assert_eq!(
            rang[0].buttons,
            [("Stop".to_owned(), "stopring:p".to_owned())]
        );
        // Every target is one the deep-link parser accepts.
        assert!(notes.iter().all(|note| navigation_target(&format!(
            "oneconnect://{}",
            note.target
        ))
        .is_some()));
    }
}
