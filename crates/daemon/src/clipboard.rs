// SPDX-License-Identifier: GPL-3.0-only
//! Shared clipboard, event driven. Incoming clips apply when the engine
//! reports a change. Local copies are sent when the operating system reports
//! one (Windows) or, where it cannot, by a check that runs only while a
//! device has clipboard sharing on.
use oneconnect_core::{Engine, Snapshot};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex, Weak},
    time::{Duration, Instant},
};

/// Copied images larger than this (as pixels) stay on this computer.
const MAX_IMAGE_BYTES: usize = 64 * 1024 * 1024;
/// How long an announced image may take to arrive.
const IMAGE_WAIT: Duration = Duration::from_secs(120);
/// Images a device said it is sending to this clipboard: (device, file name, when).
static EXPECTED: Mutex<Vec<(String, String, Instant)>> = Mutex::new(Vec::new());

/// A device allowed to use this clipboard is sending a copied image as `name`.
pub fn expect_image(peer: &str, name: &str) {
    if oneconnect_core::validate_file_name(name).is_err() {
        return;
    }
    let mut expected = EXPECTED.lock().unwrap_or_else(|p| p.into_inner());
    expected.retain(|(_, _, at)| at.elapsed() < IMAGE_WAIT);
    if expected.len() < 8 {
        expected.push((peer.to_owned(), name.to_owned(), Instant::now()));
    }
}
/// A received file that was announced as a clipboard image, once.
fn arrived_image(snapshot: &Snapshot) -> Option<PathBuf> {
    let mut expected = EXPECTED.lock().unwrap_or_else(|p| p.into_inner());
    let index = expected.iter().position(|(peer, name, at)| {
        at.elapsed() < IMAGE_WAIT
            && snapshot.transfers.iter().any(|t| {
                &t.peer_id == peer
                    && &t.file_name == name
                    && t.direction == "receive"
                    && t.status == "complete"
            })
    })?;
    let (_, name, _) = expected.remove(index);
    Some(Path::new(&snapshot.receive_directory).join(name))
}
fn image_hash(image: &arboard::ImageData<'_>) -> String {
    hex::encode(Sha256::digest(&image.bytes))
}

const FALLBACK_CHECK: Duration = Duration::from_millis(750);

#[derive(Default)]
struct Shared {
    /// The text we last set or sent; an echo of it is not a new copy.
    previous: Mutex<Option<String>>,
    /// The same for images, by hash.
    previous_image: Mutex<Option<String>>,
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
            if let Some(path) = arrived_image(&snapshot) {
                if clipboard.is_none() {
                    clipboard = arboard::Clipboard::new().ok();
                }
                let decoded = image::open(&path).ok().map(|i| i.to_rgba8());
                if let (Some(clipboard), Some(rgba)) = (clipboard.as_mut(), decoded) {
                    let data = arboard::ImageData {
                        width: rgba.width() as usize,
                        height: rgba.height() as usize,
                        bytes: rgba.into_raw().into(),
                    };
                    *shared
                        .previous_image
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = Some(image_hash(&data));
                    let _ = clipboard.set_image(data);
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
                // Not text: perhaps an image, sent as a file to devices that take clipboard images.
                if let Some(image) = clipboard.as_mut().and_then(|c| c.get_image().ok()) {
                    send_image(&engine, &shared, &peers, &mut announced, image);
                }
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

fn send_image(
    engine: &Arc<Engine>,
    shared: &Shared,
    peers: &HashSet<String>,
    announced: &mut HashSet<String>,
    image: arboard::ImageData<'_>,
) {
    let hash = image_hash(&image);
    let mut previous = shared
        .previous_image
        .lock()
        .unwrap_or_else(|p| p.into_inner());
    let fresh = previous.as_ref().is_some_and(|old| old != &hash);
    let first = previous.is_none();
    *previous = Some(hash);
    drop(previous);
    let targets: Vec<String> = peers.intersection(announced).cloned().collect();
    *announced = peers.clone();
    if first
        || !fresh
        || image.bytes.len() > MAX_IMAGE_BYTES
        || crate::system::clipboard_is_sensitive()
    {
        return;
    }
    let Some(rgba) = image::RgbaImage::from_raw(
        image.width as u32,
        image.height as u32,
        image.bytes.into_owned(),
    ) else {
        return;
    };
    let dir = std::env::temp_dir().join("oneconnect-clipboard");
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let name = format!("clipboard-{seconds}.png");
    let path = dir.join(&name);
    if std::fs::create_dir_all(&dir).is_err() || rgba.save(&path).is_err() {
        return;
    }
    for peer in targets {
        // Announce first, so the device puts it on its clipboard when it arrives.
        if engine
            .channel_send(
                &peer,
                "clipboard",
                "image",
                serde_json::json!({ "name": name }),
            )
            .is_ok()
        {
            let _ = engine.send_file(&peer, &path);
        }
    }
}

fn sync_peers(snapshot: &Snapshot) -> HashSet<String> {
    snapshot
        .peers
        .iter()
        .filter(|p| p.paired && p.online && p.permissions.sync_clipboard)
        .map(|p| p.id.clone())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_announced_image_from_that_device_goes_on_the_clipboard_once() {
        let snapshot = |peer: &str, name: &str| -> Snapshot {
            serde_json::from_value(serde_json::json!({
                "localDevice": {"id": "pc", "name": "PC", "platform": "windows", "deviceType": "desktop", "port": 1},
                "peers": [], "pairingRequests": [], "messages": [], "discoveryRunning": false,
                "receiveDirectory": "/received",
                "transfers": [{"id": "t", "peerId": peer, "fileName": name, "totalBytes": 1, "transferredBytes": 1,
                    "direction": "receive", "status": "complete", "error": null}]
            }))
            .unwrap()
        };
        assert!(arrived_image(&snapshot("phone", "clipboard-1.png")).is_none());
        expect_image("phone", "clipboard-1.png");
        expect_image("phone", "../escape.png");
        assert!(arrived_image(&snapshot("other", "clipboard-1.png")).is_none());
        assert_eq!(
            arrived_image(&snapshot("phone", "clipboard-1.png")),
            Some(Path::new("/received").join("clipboard-1.png"))
        );
        assert!(arrived_image(&snapshot("phone", "clipboard-1.png")).is_none());
        assert!(arrived_image(&snapshot("phone", "../escape.png")).is_none());
    }
}
