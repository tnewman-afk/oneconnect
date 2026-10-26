// SPDX-License-Identifier: GPL-3.0-only
//! Shared clipboard, event driven. Incoming clips apply when the engine
//! reports a change. Local copies are sent when the operating system reports
//! one (Windows) or, where it cannot, by a check that runs only while a
//! device has clipboard sharing on.
use oneconnect_core::{Engine, Snapshot};
use std::{
    collections::HashSet,
    sync::{mpsc, Arc, Mutex, Weak},
    time::Duration,
};

const FALLBACK_CHECK: Duration = Duration::from_millis(750);

#[derive(Default)]
struct Shared {
    /// The text we last set or sent; an echo of it is not a new copy.
    previous: Mutex<Option<String>>,
    /// Online devices with shared clipboard on, on this side.
    peers: Mutex<HashSet<String>>,
}

/// Runs in the desktop user's session and retains ownership for Linux clipboards.
pub fn monitor(engine: Weak<Engine>) {
    let shared = Arc::new(Shared::default());
    let (copied, copies) = mpsc::channel::<()>();
    let watched = {
        let copied = Mutex::new(copied.clone());
        crate::system::watch_clipboard(move || {
            if let Ok(copied) = copied.lock() {
                let _ = copied.send(());
            }
        })
    };
    incoming(engine.clone(), shared.clone(), copied);
    outgoing(engine, shared, copies, watched);
}

fn incoming(engine: Weak<Engine>, shared: Arc<Shared>, wake_outgoing: mpsc::Sender<()>) {
    std::thread::spawn(move || {
        let Some(first) = engine.upgrade() else {
            return;
        };
        let (_, snapshot, mut changes) = first.subscribe();
        drop(first);
        let mut seen: HashSet<String> = snapshot.messages.iter().map(|m| m.id.clone()).collect();
        let mut clipboard = None;
        let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
            .enable_time()
            .build()
        else {
            return;
        };
        loop {
            let Some(engine) = engine.upgrade() else {
                break;
            };
            let snapshot = engine.snapshot();
            drop(engine);
            let peers = sync_peers(&snapshot);
            let enabled = !peers.is_empty();
            let was_enabled = {
                let mut current = shared.peers.lock().unwrap_or_else(|p| p.into_inner());
                let was = !current.is_empty();
                *current = peers;
                was
            };
            if enabled && !was_enabled {
                // Wake the fallback checker, which sleeps while sharing is off.
                let _ = wake_outgoing.send(());
            }
            let message = snapshot.messages.iter().rfind(|m| {
                !seen.contains(&m.id)
                    && m.direction == "receive"
                    && (m.kind == "clipboard" || m.kind == "clipboardSync")
                    && snapshot.peers.iter().any(|p| {
                        p.id == m.peer_id
                            && p.paired
                            && p.permissions.receive_text
                            && (m.kind != "clipboardSync" || p.permissions.sync_clipboard)
                    })
            });
            if let Some(message) = message {
                if clipboard.is_none() {
                    clipboard = arboard::Clipboard::new().ok();
                }
                if let Some(clipboard) = clipboard.as_mut() {
                    // Record before setting, so the change event is an echo.
                    *shared.previous.lock().unwrap_or_else(|p| p.into_inner()) =
                        Some(message.text.clone());
                    let _ = clipboard.set_text(&message.text);
                }
            }
            seen = snapshot.messages.iter().map(|m| m.id.clone()).collect();
            if runtime.block_on(changes.changed()).is_err() {
                break;
            }
        }
    });
}

fn outgoing(engine: Weak<Engine>, shared: Arc<Shared>, copies: mpsc::Receiver<()>, watched: bool) {
    std::thread::spawn(move || {
        let mut clipboard = None;
        let mut announced: HashSet<String> = HashSet::new();
        loop {
            let enabled = !shared
                .peers
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .is_empty();
            // Without OS notifications, check only while sharing is on.
            let signal = if watched || !enabled {
                copies.recv().map_err(|_| ())
            } else {
                match copies.recv_timeout(FALLBACK_CHECK) {
                    Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => Ok(()),
                    Err(mpsc::RecvTimeoutError::Disconnected) => Err(()),
                }
            };
            if signal.is_err() {
                break;
            }
            let Some(engine) = engine.upgrade() else {
                break;
            };
            let peers = shared
                .peers
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if peers.is_empty() {
                announced.clear();
                *shared.previous.lock().unwrap_or_else(|p| p.into_inner()) = None;
                continue;
            }
            if clipboard.is_none() {
                clipboard = arboard::Clipboard::new().ok();
            }
            let Some(text) = clipboard.as_mut().and_then(|c| c.get_text().ok()) else {
                continue;
            };
            let mut previous = shared.previous.lock().unwrap_or_else(|p| p.into_inner());
            let fresh = previous.as_ref().is_some_and(|old| old != &text);
            let first = previous.is_none();
            *previous = Some(text.clone());
            drop(previous);
            // The first read after sharing turns on is a baseline, not a copy.
            if first
                || !fresh
                || text.trim().is_empty()
                || text.len() > 32768
                || crate::system::clipboard_is_sensitive()
            {
                announced = peers;
                continue;
            }
            for peer in peers.intersection(&announced) {
                let _ = engine.send_text(peer, &text, "clipboardSync");
            }
            announced = peers;
        }
    });
}

fn sync_peers(snapshot: &Snapshot) -> HashSet<String> {
    snapshot
        .peers
        .iter()
        .filter(|p| p.paired && p.online && p.permissions.sync_clipboard)
        .map(|p| p.id.clone())
        .collect()
}
