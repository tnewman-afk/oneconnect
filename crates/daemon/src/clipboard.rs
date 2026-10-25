// SPDX-License-Identifier: GPL-3.0-only
use oneconnect_core::Engine;
use std::{
    collections::HashSet,
    sync::{Arc, Weak},
    time::Duration,
};

/// Runs in the desktop user's session and retains ownership for Linux clipboards.
pub fn monitor(engine: Weak<Engine>) {
    std::thread::spawn(move || {
        let mut clipboard = None;
        let mut seen = HashSet::new();
        let mut previous: Option<String> = None;
        let mut previous_peers = HashSet::new();
        loop {
            std::thread::sleep(Duration::from_millis(750));
            let Some(engine): Option<Arc<Engine>> = engine.upgrade() else {
                break;
            };
            let snapshot = engine.snapshot();
            let incoming = snapshot.messages.iter().rfind(|m| {
                !seen.contains(&m.id)
                    && (m.kind == "clipboard" || m.kind == "clipboardSync")
                    && snapshot.peers.iter().any(|p| {
                        p.id == m.peer_id
                            && p.paired
                            && p.permissions.receive_text
                            && (m.kind != "clipboardSync" || p.permissions.sync_clipboard)
                    })
            });
            let needs_clipboard = incoming.is_some()
                || snapshot
                    .peers
                    .iter()
                    .any(|p| p.paired && p.online && p.permissions.sync_clipboard);
            if needs_clipboard && clipboard.is_none() {
                clipboard = arboard::Clipboard::new().ok();
            }
            if let (Some(message), Some(clipboard)) = (incoming, clipboard.as_mut()) {
                if clipboard.set_text(&message.text).is_ok() {
                    previous = Some(message.text.clone());
                }
            }
            seen = snapshot.messages.iter().map(|m| m.id.clone()).collect();
            let peers: HashSet<_> = snapshot
                .peers
                .iter()
                .filter(|p| p.paired && p.online && p.permissions.sync_clipboard)
                .map(|p| p.id.clone())
                .collect();
            if !peers.is_empty() {
                if let Some(text) = clipboard.as_mut().and_then(|c| c.get_text().ok()) {
                    if previous.as_ref().is_some_and(|old| old != &text)
                        && !text.trim().is_empty()
                        && text.len() <= 32768
                    {
                        for peer in peers.intersection(&previous_peers) {
                            let _ = engine.send_text(peer, &text, "clipboardSync");
                        }
                    }
                    previous = Some(text);
                }
            } else {
                previous = None;
            }
            previous_peers = peers;
        }
    });
}
