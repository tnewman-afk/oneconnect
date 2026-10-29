// SPDX-License-Identifier: GPL-3.0-only
//! Shared mouse and keyboard (plan §14, Phase 4, 4.7). When the person sets a
//! device beside this PC (Settings › that device), pushing the pointer off
//! that edge of the screen moves it onto the other device, and the keyboard
//! follows. This PC keeps a cursor of its own on the other screen and sends
//! absolute positions, so acceleration on either side can't make them drift;
//! moving back past the edge, Ctrl+Alt+Esc, or the device leaving or
//! withdrawing permission brings control back, and everything held there is
//! let go. The other device needs this PC allowed to use its `input`.
//!
//! Capturing needs Windows' low-level hooks. Linux would need the
//! InputCapture portal with libei (or X11 grabs); a Linux PC can be the
//! receiving side but not the controlling one yet.
use oneconnect_core::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Weak;

/// Which edge of this PC's screen leads to the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

/// The device beside this PC (kept in pc-settings.json).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ShareInput {
    pub peer_id: String,
    pub side: Side,
}

/// What the hook saw, for the sending task.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    /// Control moved to the device, at this spot (0–1 each way).
    Enter(f64, f64),
    MoveTo(f64, f64),
    Button(&'static str, bool),
    Scroll(i32, i32),
    Key {
        code: &'static str,
        down: bool,
        text: Option<String>,
    },
    /// Control came back: let go of everything over there.
    Leave,
}

/// The virtual cursor on the other screen. Pure, so the crossing rules are testable.
#[derive(Debug, Clone, PartialEq)]
pub struct Cursor {
    pub side: Side,
    /// The other screen, in pixels.
    pub size: (f64, f64),
    pub x: f64,
    pub y: f64,
}

impl Cursor {
    /// Entering from this PC's edge at `along` (0–1 along that edge).
    pub fn enter(side: Side, size: (f64, f64), along: f64) -> Self {
        let (w, h) = size;
        let along = along.clamp(0.0, 1.0);
        let (x, y) = match side {
            Side::Right => (0.0, along * (h - 1.0)),
            Side::Left => (w - 1.0, along * (h - 1.0)),
            Side::Bottom => (along * (w - 1.0), 0.0),
            Side::Top => (along * (w - 1.0), h - 1.0),
        };
        Self { side, size, x, y }
    }

    /// Move by a step; `Some(along)` when that crosses back to this PC.
    pub fn step(&mut self, dx: f64, dy: f64) -> Option<f64> {
        let (w, h) = self.size;
        let (x, y) = (self.x + dx, self.y + dy);
        let back = match self.side {
            Side::Right => x < 0.0,
            Side::Left => x > w - 1.0,
            Side::Bottom => y < 0.0,
            Side::Top => y > h - 1.0,
        };
        self.x = x.clamp(0.0, w - 1.0);
        self.y = y.clamp(0.0, h - 1.0);
        back.then(|| match self.side {
            Side::Left | Side::Right => self.y / (h - 1.0).max(1.0),
            Side::Top | Side::Bottom => self.x / (w - 1.0).max(1.0),
        })
    }

    pub fn position(&self) -> (f64, f64) {
        (
            self.x / (self.size.0 - 1.0).max(1.0),
            self.y / (self.size.1 - 1.0).max(1.0),
        )
    }
}

/// Where the device's pointer lives: its own screen size, or a usual one.
fn screen_of(engine: &Engine, peer: &str) -> (f64, f64) {
    engine
        .snapshot()
        .channels
        .iter()
        .find(|s| s.peer_id == peer && s.channel == "pen" && s.key == "screen")
        .and_then(|s| Some((s.body["w"].as_f64()?, s.body["h"].as_f64()?)))
        .filter(|(w, h)| *w >= 100.0 && *h >= 100.0)
        .unwrap_or((1920.0, 1080.0))
}

/// The device beside this PC, if it is here and lets this PC use its input.
fn target(engine: &Engine) -> Option<(ShareInput, (f64, f64), bool)> {
    let share = crate::channels::settings().share?;
    let snapshot = engine.snapshot();
    let peer = snapshot.peers.iter().find(|p| p.id == share.peer_id)?;
    let allowed = peer.paired
        && peer.online
        && peer
            .grants_from_peer
            .as_ref()
            .is_some_and(|g| g.iter().any(|f| f == "input"));
    let phone = peer.platform == "android";
    allowed.then(|| (share.clone(), screen_of(engine, &share.peer_id), phone))
}

/// The messages for one hook event, for a PC or for a phone/tablet (which take text and named keys).
pub fn messages(out: &Out, phone: bool) -> Vec<(&'static str, Value)> {
    match out {
        Out::Enter(x, y) | Out::MoveTo(x, y) => vec![("moveTo", json!({ "x": x, "y": y }))],
        Out::Button(button, down) => vec![("button", json!({ "button": button, "down": down }))],
        Out::Scroll(dx, dy) => vec![("scroll", json!({ "dx": dx, "dy": dy }))],
        Out::Key { code, down, text } if phone => {
            if !down {
                return vec![];
            }
            if let Some(name) = crate::keymap::phone_key(code) {
                vec![("key", json!({ "key": name }))]
            } else if let Some(text) = text.as_ref().filter(|t| !t.is_empty()) {
                vec![("text", json!({ "text": text }))]
            } else {
                vec![]
            }
        }
        Out::Key { code, down, .. } => vec![("keyCode", json!({ "code": code, "down": down }))],
        Out::Leave if phone => vec![],
        Out::Leave => vec![("release", json!({}))],
    }
}

/// Run sharing for this PC's life: hooks on their own thread, sending here.
pub async fn monitor(engine: Weak<Engine>) {
    let Some(mut events) = platform::start() else {
        return;
    };
    let mut current: Option<(String, bool)> = None;
    let mut tick = tokio::time::interval(std::time::Duration::from_secs(1));
    loop {
        tokio::select! {
            event = events.recv() => {
                let Some(event) = event else { return };
                let Some(engine) = engine.upgrade() else { return };
                // Positions pile up faster than they're worth sending: keep the newest.
                let mut batch = vec![event];
                while let Ok(next) = events.try_recv() {
                    match (batch.last(), &next) {
                        (Some(Out::MoveTo(..)), Out::MoveTo(..)) => *batch.last_mut().expect("not empty") = next,
                        _ => batch.push(next),
                    }
                }
                let Some((peer, phone)) = current.clone() else { continue };
                for out in batch {
                    for (key, body) in messages(&out, phone) {
                        let _ = engine.channel_send(&peer, "input", key, body);
                    }
                }
            }
            _ = tick.tick() => {
                let Some(engine) = engine.upgrade() else { return };
                let found = target(&engine);
                current = found.as_ref().map(|(s, _, phone)| (s.peer_id.clone(), *phone));
                platform::configure(found.map(|(s, size, _)| (s.side, size)));
            }
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{Cursor, Out, Side};
    use std::sync::Mutex;
    use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
    use windows_sys::Win32::{
        Foundation::{LPARAM, LRESULT, POINT, WPARAM},
        UI::{
            Input::KeyboardAndMouse::{
                GetKeyboardState, MapVirtualKeyW, ToUnicode, MAPVK_VK_TO_VSC, VK_ESCAPE,
            },
            WindowsAndMessaging::{
                CallNextHookEx, GetMessageW, GetSystemMetrics, SetCursorPos, SetWindowsHookExW,
                KBDLLHOOKSTRUCT, LLKHF_EXTENDED, LLKHF_INJECTED, LLMHF_INJECTED, MSG,
                MSLLHOOKSTRUCT, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
                SM_YVIRTUALSCREEN, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP,
                WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
                WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_SYSKEYDOWN,
                WM_SYSKEYUP,
            },
        },
    };

    struct Hook {
        tx: UnboundedSender<Out>,
        config: Option<(Side, (f64, f64))>,
        cursor: Option<Cursor>,
        park: POINT,
        /// Keys held here before control moved, so their release still reaches this PC.
        local: Vec<u32>,
        ctrl: bool,
        alt: bool,
    }
    static HOOK: Mutex<Option<Hook>> = Mutex::new(None);

    pub fn start() -> Option<UnboundedReceiver<Out>> {
        let (tx, rx) = unbounded_channel();
        *HOOK.lock().unwrap_or_else(|p| p.into_inner()) = Some(Hook {
            tx,
            config: None,
            cursor: None,
            park: POINT { x: 0, y: 0 },
            local: vec![],
            ctrl: false,
            alt: false,
        });
        std::thread::Builder::new()
            .name("oneconnect-share".into())
            .spawn(|| {
                // SAFETY: hooks are installed and pumped on this thread for its whole life.
                unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), std::ptr::null_mut(), 0);
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), std::ptr::null_mut(), 0);
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
                }
            })
            .ok()?;
        Some(rx)
    }

    /// The device beside this PC, or none; losing it hands control back.
    pub fn configure(config: Option<(Side, (f64, f64))>) {
        let mut guard = HOOK.lock().unwrap_or_else(|p| p.into_inner());
        let Some(hook) = guard.as_mut() else { return };
        if config.map(|c| c.0) != hook.config.map(|c| c.0) && hook.cursor.take().is_some() {
            let _ = hook.tx.send(Out::Leave);
        }
        hook.config = config;
        if let (Some(cursor), Some((_, size))) = (hook.cursor.as_mut(), config) {
            cursor.size = size;
        }
    }

    /// This PC's whole desktop: left, top, width, height.
    fn desktop() -> (i32, i32, i32, i32) {
        // SAFETY: plain Win32 calls.
        unsafe {
            (
                GetSystemMetrics(SM_XVIRTUALSCREEN),
                GetSystemMetrics(SM_YVIRTUALSCREEN),
                GetSystemMetrics(SM_CXVIRTUALSCREEN),
                GetSystemMetrics(SM_CYVIRTUALSCREEN),
            )
        }
    }

    /// Back on this PC, at the matching spot just inside the edge.
    fn come_back(hook: &mut Hook, side: Side, along: f64) {
        let (left, top, w, h) = desktop();
        let (x, y) = match side {
            Side::Right => (left + w - 3, top + (along * f64::from(h - 1)) as i32),
            Side::Left => (left + 2, top + (along * f64::from(h - 1)) as i32),
            Side::Bottom => (left + (along * f64::from(w - 1)) as i32, top + h - 3),
            Side::Top => (left + (along * f64::from(w - 1)) as i32, top + 2),
        };
        hook.cursor = None;
        // SAFETY: plain Win32 call.
        unsafe { SetCursorPos(x, y) };
        let _ = hook.tx.send(Out::Leave);
    }

    unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: Windows passes an MSLLHOOKSTRUCT for WH_MOUSE_LL.
        let info = unsafe { &*(lparam as *const MSLLHOOKSTRUCT) };
        if code < 0 || info.flags & LLMHF_INJECTED != 0 {
            return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
        }
        let mut guard = HOOK.lock().unwrap_or_else(|p| p.into_inner());
        let Some(hook) = guard.as_mut() else {
            return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
        };
        let message = wparam as u32;
        if hook.cursor.is_none() {
            let (Some((side, size)), WM_MOUSEMOVE) = (hook.config, message) else {
                return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
            };
            let (left, top, w, h) = desktop();
            let pt = info.pt;
            let at_edge = match side {
                Side::Right => pt.x >= left + w - 1,
                Side::Left => pt.x <= left,
                Side::Bottom => pt.y >= top + h - 1,
                Side::Top => pt.y <= top,
            };
            if !at_edge {
                return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
            }
            let along = match side {
                Side::Left | Side::Right => f64::from(pt.y - top) / f64::from((h - 1).max(1)),
                Side::Top | Side::Bottom => f64::from(pt.x - left) / f64::from((w - 1).max(1)),
            };
            let cursor = Cursor::enter(side, size, along);
            let (x, y) = cursor.position();
            hook.park = POINT {
                x: pt.x.clamp(left + 1, left + w - 2),
                y: pt.y.clamp(top + 1, top + h - 2),
            };
            hook.cursor = Some(cursor);
            // SAFETY: plain Win32 call.
            unsafe { SetCursorPos(hook.park.x, hook.park.y) };
            let _ = hook.tx.send(Out::Enter(x, y));
            return 1;
        }
        // Controlling the other device: nothing here moves or clicks.
        match message {
            WM_MOUSEMOVE => {
                let (dx, dy) = (
                    f64::from(info.pt.x - hook.park.x),
                    f64::from(info.pt.y - hook.park.y),
                );
                let cursor = hook.cursor.as_mut().expect("controlling");
                let side = cursor.side;
                if let Some(along) = cursor.step(dx, dy) {
                    come_back(hook, side, along);
                } else {
                    let (x, y) = cursor.position();
                    let _ = hook.tx.send(Out::MoveTo(x, y));
                }
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP => {
                drop(hook.tx.send(Out::Button("left", message == WM_LBUTTONDOWN)))
            }
            WM_RBUTTONDOWN | WM_RBUTTONUP => drop(
                hook.tx
                    .send(Out::Button("right", message == WM_RBUTTONDOWN)),
            ),
            WM_MBUTTONDOWN | WM_MBUTTONUP => drop(
                hook.tx
                    .send(Out::Button("middle", message == WM_MBUTTONDOWN)),
            ),
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                // One notch (120) scrolls like the touchpad's 30-pixel step, the opposite way to the wheel.
                let delta = i32::from((info.mouseData >> 16) as i16);
                let step = -delta / 4;
                let _ = hook.tx.send(if message == WM_MOUSEWHEEL {
                    Out::Scroll(0, step)
                } else {
                    Out::Scroll(-step, 0)
                });
            }
            _ => {}
        }
        1
    }

    unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: Windows passes a KBDLLHOOKSTRUCT for WH_KEYBOARD_LL.
        let info = unsafe { &*(lparam as *const KBDLLHOOKSTRUCT) };
        if code < 0 || info.flags & LLKHF_INJECTED != 0 {
            return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
        }
        let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let up = matches!(wparam as u32, WM_KEYUP | WM_SYSKEYUP);
        let mut guard = HOOK.lock().unwrap_or_else(|p| p.into_inner());
        let Some(hook) = guard.as_mut() else {
            return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
        };
        let vk = info.vkCode;
        // Modifiers, by either side's key.
        match vk {
            0xA2 | 0xA3 => hook.ctrl = down || (!up && hook.ctrl),
            0xA4 | 0xA5 => hook.alt = down || (!up && hook.alt),
            _ => {}
        }
        if hook.cursor.is_none() {
            if down && !hook.local.contains(&vk) {
                hook.local.push(vk);
            } else if up {
                hook.local.retain(|k| *k != vk);
            }
            return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
        }
        // A key held before control moved is let go here, where it was pressed.
        if up && hook.local.contains(&vk) {
            hook.local.retain(|k| *k != vk);
            return unsafe { CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam) };
        }
        // Ctrl+Alt+Esc always brings control back.
        if down && vk == u32::from(VK_ESCAPE) && hook.ctrl && hook.alt {
            let cursor = hook.cursor.clone().expect("controlling");
            let along = match cursor.side {
                Side::Left | Side::Right => cursor.position().1,
                Side::Top | Side::Bottom => cursor.position().0,
            };
            come_back(hook, cursor.side, along);
            return 1;
        }
        if let Some(code) = crate::keymap::code_of(vk as u16, info.flags & LLKHF_EXTENDED != 0) {
            let text = down.then(|| typed(vk, info.scanCode)).flatten();
            let _ = hook.tx.send(Out::Key { code, down, text });
        }
        1
    }

    /// The character a key would type here (for phones and tablets, which take text).
    fn typed(vk: u32, scan: u32) -> Option<String> {
        let mut state = [0u8; 256];
        let mut buffer = [0u16; 8];
        // SAFETY: buffers of the sizes passed.
        let written = unsafe {
            GetKeyboardState(state.as_mut_ptr());
            let scan = if scan == 0 {
                MapVirtualKeyW(vk, MAPVK_VK_TO_VSC)
            } else {
                scan
            };
            ToUnicode(
                vk,
                scan,
                state.as_ptr(),
                buffer.as_mut_ptr(),
                buffer.len() as i32,
                4,
            )
        };
        (written > 0)
            .then(|| String::from_utf16_lossy(&buffer[..written as usize]))
            .filter(|t| !t.chars().any(char::is_control))
    }
}

#[cfg(not(windows))]
mod platform {
    use super::{Out, Side};
    pub fn start() -> Option<tokio::sync::mpsc::UnboundedReceiver<Out>> {
        None
    }
    pub fn configure(_: Option<(Side, (f64, f64))>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_enters_opposite_the_edge_and_returns_where_it_crossed() {
        let mut cursor = Cursor::enter(Side::Right, (1001.0, 501.0), 0.5);
        assert_eq!((cursor.x, cursor.y), (0.0, 250.0));
        assert_eq!(cursor.step(400.0, 100.0), None);
        assert_eq!(cursor.position(), (0.4, 0.7));
        // It stops at the far edges instead of leaving.
        assert_eq!(cursor.step(5000.0, 5000.0), None);
        assert_eq!(cursor.position(), (1.0, 1.0));
        // Back past the near edge: control returns at the same height.
        cursor.step(-500.0, -250.0);
        assert_eq!(cursor.step(-600.0, 0.0), Some(0.5));
        let mut above = Cursor::enter(Side::Top, (101.0, 101.0), 0.25);
        assert_eq!((above.x, above.y), (25.0, 100.0));
        assert_eq!(above.step(0.0, 5.0), Some(0.25));
    }

    #[test]
    fn phones_get_text_and_named_keys_and_pcs_get_raw_keys() {
        let a = Out::Key {
            code: "KeyA",
            down: true,
            text: Some("a".into()),
        };
        assert_eq!(
            messages(&a, false),
            [("keyCode", json!({ "code": "KeyA", "down": true }))]
        );
        assert_eq!(messages(&a, true), [("text", json!({ "text": "a" }))]);
        let up = Out::Key {
            code: "KeyA",
            down: false,
            text: None,
        };
        assert!(messages(&up, true).is_empty());
        let back = Out::Key {
            code: "Escape",
            down: true,
            text: None,
        };
        assert_eq!(messages(&back, true), [("key", json!({ "key": "back" }))]);
        assert_eq!(messages(&Out::Leave, false), [("release", json!({}))]);
        assert_eq!(
            messages(&Out::Enter(0.0, 0.5), true),
            [("moveTo", json!({ "x": 0.0, "y": 0.5 }))]
        );
    }

    #[test]
    fn settings_name_a_device_and_a_side() {
        let share: ShareInput =
            serde_json::from_value(json!({ "peerId": "pc2", "side": "left" })).unwrap();
        assert_eq!(
            share,
            ShareInput {
                peer_id: "pc2".into(),
                side: Side::Left
            }
        );
        assert!(
            serde_json::from_value::<ShareInput>(json!({ "peerId": "pc2", "side": "behind" }))
                .is_err()
        );
    }
}
