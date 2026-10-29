// SPDX-License-Identifier: GPL-3.0-only
//! PC → phone notifications (plan §14, Phase 4, 4.13). On Linux the daemon
//! watches the session bus for notifications other apps show and shares them
//! on the `notifications` channel the way phones do, so only devices this PC
//! allowed to see its notifications get them. It watches only while such a
//! device is connected. Windows gives unpackaged apps no notification
//! listener, so there this PC shares none (an OS restriction).
use oneconnect_core::Engine;
use serde_json::{json, Value};
use std::{
    sync::Weak,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

/// Shared notifications kept at once, and how long each stays.
const MAX_SHARED: usize = 20;
const LIFETIME: Duration = Duration::from_secs(30 * 60);
/// Apps whose notifications are never forwarded: OneConnect's own.
const OWN: [&str; 2] = ["OneConnect", "oneconnect"];

/// One notification another app showed on this PC.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub app: String,
    pub summary: String,
    pub body: String,
}

/// Reads `dbus-monitor` output: the first five arguments of each `Notify`
/// call are app name, replaces id, icon, summary and body.
#[derive(Default)]
pub struct Parser {
    block: Option<Vec<String>>,
}

impl Parser {
    /// Feed one line; returns a notification when a `Notify` call is complete.
    pub fn line(&mut self, line: &str) -> Option<Shown> {
        // A message header; anything else is an argument or the rest of a multi-line string.
        let header = ["method call ", "method return ", "signal ", "error "]
            .iter()
            .any(|h| line.starts_with(h));
        let done = if header { self.block.take() } else { None };
        if header {
            if line.contains("member=Notify") && line.starts_with("method call") {
                self.block = Some(vec![]);
            }
        } else if let Some(block) = self.block.as_mut() {
            block.push(line.to_owned());
            // Five top-level arguments are all that's needed; stop there.
            if top_level(block).len() >= 5 {
                return self.block.take().and_then(|b| shown(&b));
            }
        }
        done.and_then(|b| shown(&b))
    }
}

fn top_level(block: &[String]) -> Vec<String> {
    let mut out = vec![];
    let mut i = 0;
    while i < block.len() && out.len() < 5 {
        let line = &block[i];
        if let Some(rest) = line.strip_prefix("   string \"") {
            // A string with line breaks continues until a line ends the quote.
            let mut value = rest.to_owned();
            while !value.ends_with('"') {
                i += 1;
                let Some(next) = block.get(i) else {
                    return out;
                };
                value.push('\n');
                value.push_str(next);
            }
            value.pop();
            out.push(value);
        } else if line.starts_with("   ") && !line.starts_with("    ") {
            out.push(line.trim().to_owned());
        }
        i += 1;
    }
    out
}

fn shown(block: &[String]) -> Option<Shown> {
    let args = top_level(block);
    let [app, _replaces, _icon, summary, body] = <[String; 5]>::try_from(args).ok()?;
    let body = strip_markup(&body);
    (!summary.trim().is_empty() || !body.trim().is_empty()).then_some(Shown { app, summary, body })
}

/// Notification bodies may carry simple markup (`<b>`, `<a href>`); phones get plain text.
fn strip_markup(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_tag = false;
    for c in text.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Whether a notification goes to devices: not OneConnect's own, not an app the person muted.
pub fn forwarded(shown: &Shown, muted: &[String]) -> bool {
    !OWN.contains(&shown.app.as_str()) && !muted.contains(&shown.app)
}

pub fn body(shown: &Shown, time: u64) -> Value {
    let app = if shown.app.is_empty() {
        "app".to_owned()
    } else {
        shown.app.clone()
    };
    json!({
        "app": app.chars().take(200).collect::<String>(),
        "appName": app.chars().take(80).collect::<String>(),
        "title": shown.summary.chars().take(200).collect::<String>(),
        "text": shown.body.chars().take(1000).collect::<String>(),
        "time": time,
        "actions": [],
    })
}

/// What this PC is sharing now: key, app, summary and when.
#[derive(Default)]
pub struct Shared {
    items: Vec<(String, String, String, u64)>,
    next: u64,
}

impl Shared {
    /// Key for a new notification, plus keys that should be removed to make room or
    /// because the same app updated the same notification (a download's progress).
    pub fn add(&mut self, shown: &Shown, now: u64) -> (String, Vec<String>) {
        let mut gone = vec![];
        if let Some(i) = self.items.iter().position(|(_, app, summary, at)| {
            *app == shown.app && *summary == shown.summary && now.saturating_sub(*at) < 60
        }) {
            let (key, ..) = self.items.remove(i);
            self.items
                .push((key.clone(), shown.app.clone(), shown.summary.clone(), now));
            return (key, gone);
        }
        while self.items.len() >= MAX_SHARED {
            gone.push(self.items.remove(0).0);
        }
        self.next += 1;
        let key = format!("pc:{}", self.next);
        self.items
            .push((key.clone(), shown.app.clone(), shown.summary.clone(), now));
        (key, gone)
    }
    /// Keys past their lifetime.
    pub fn expire(&mut self, now: u64) -> Vec<String> {
        let (old, keep): (Vec<_>, Vec<_>) = self
            .items
            .drain(..)
            .partition(|(.., at)| now.saturating_sub(*at) >= LIFETIME.as_secs());
        self.items = keep;
        old.into_iter().map(|(key, ..)| key).collect()
    }
    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.items.len();
        self.items.retain(|(k, ..)| k != key);
        self.items.len() != before
    }
    pub fn remove_app(&mut self, app: &str) -> Vec<String> {
        let (gone, keep): (Vec<_>, Vec<_>) = self.items.drain(..).partition(|(_, a, ..)| a == app);
        self.items = keep;
        gone.into_iter().map(|(key, ..)| key).collect()
    }
    pub fn clear(&mut self) -> Vec<String> {
        self.items.drain(..).map(|(key, ..)| key).collect()
    }
}

pub(crate) static SHARED: std::sync::Mutex<Option<Shared>> = std::sync::Mutex::new(None);

pub(crate) fn with_shared<T>(f: impl FnOnce(&mut Shared) -> T) -> T {
    let mut guard = SHARED.lock().unwrap_or_else(|p| p.into_inner());
    f(guard.get_or_insert_with(Shared::default))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn unshare(engine: &Engine, keys: Vec<String>) {
    for key in keys {
        let _ = engine.channel_set("notifications", &key, None);
    }
}

/// Watch this PC's notifications while a device may see them.
pub async fn monitor(engine: Weak<Engine>) {
    if !cfg!(target_os = "linux") {
        return;
    }
    loop {
        let Some(strong) = engine.upgrade() else {
            return;
        };
        let watched = !strong.channel_audience("notifications").is_empty();
        drop(strong);
        if watched {
            watch(&engine).await;
            if let Some(engine) = engine.upgrade() {
                unshare(&engine, with_shared(Shared::clear));
            }
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

async fn watch(engine: &Weak<Engine>) {
    use tokio::io::AsyncBufReadExt;
    let Ok(mut child) = tokio::process::Command::new("dbus-monitor")
        .args([
            "--session",
            "type='method_call',interface='org.freedesktop.Notifications',member='Notify'",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return;
    };
    let Some(stdout) = child.stdout.take() else {
        return;
    };
    let mut lines = tokio::io::BufReader::new(stdout).lines();
    let mut parser = Parser::default();
    let mut tick = tokio::time::interval(Duration::from_secs(5));
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Ok(Some(line)) = line else { return };
                let Some(shown) = parser.line(&line) else { continue };
                let Some(engine) = engine.upgrade() else { return };
                if !forwarded(&shown, &crate::channels::settings().muted_apps) {
                    continue;
                }
                let time = now();
                let (key, gone) = with_shared(|s| s.add(&shown, time));
                unshare(&engine, gone);
                let _ = engine.channel_set("notifications", &key, Some(body(&shown, time)));
            }
            _ = tick.tick() => {
                let Some(engine) = engine.upgrade() else { return };
                unshare(&engine, with_shared(|s| s.expire(now())));
                // Nobody may see them any more: stop watching.
                if engine.channel_audience("notifications").is_empty() {
                    return;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(text: &str) -> Vec<Shown> {
        let mut parser = Parser::default();
        text.lines().filter_map(|l| parser.line(l)).collect()
    }

    #[test]
    fn notify_calls_from_dbus_monitor_become_notifications() {
        let out = feed(concat!(
            "signal time=1.0 sender=org.freedesktop.DBus -> destination=:1.9 serial=2 path=/org/freedesktop/DBus; interface=org.freedesktop.DBus; member=NameAcquired\n",
            "   string \":1.9\"\n",
            "method call time=2.0 sender=:1.40 -> destination=:1.12 serial=7 path=/org/freedesktop/Notifications; interface=org.freedesktop.Notifications; member=Notify\n",
            "   string \"Thunderbird\"\n",
            "   uint32 0\n",
            "   string \"mail\"\n",
            "   string \"Sam Lee\"\n",
            "   string \"Lunch <b>tomorrow</b>?\n",
            "Bring the map &amp; keys\"\n",
            "   array [\n",
            "   ]\n",
            "   int32 -1\n",
            "method call time=3.0 sender=:1.41 -> destination=:1.12 serial=8 path=/org/freedesktop/Notifications; interface=org.freedesktop.Notifications; member=Notify\n",
            "   string \"notify-send\"\n",
            "   uint32 0\n",
            "   string \"\"\n",
            "   string \"Build finished\"\n",
            "   string \"\"\n",
        ));
        assert_eq!(
            out,
            [
                Shown {
                    app: "Thunderbird".into(),
                    summary: "Sam Lee".into(),
                    body: "Lunch tomorrow?\nBring the map & keys".into()
                },
                Shown {
                    app: "notify-send".into(),
                    summary: "Build finished".into(),
                    body: String::new()
                },
            ]
        );
    }

    #[test]
    fn empty_own_and_muted_notifications_are_not_forwarded() {
        assert!(feed("method call time=1 sender=:1 -> destination=:2 serial=1 path=/; interface=org.freedesktop.Notifications; member=Notify\n   string \"x\"\n   uint32 0\n   string \"\"\n   string \"\"\n   string \"\"\n").is_empty());
        let own = Shown {
            app: "OneConnect".into(),
            summary: "Pixel 9".into(),
            body: String::new(),
        };
        let chat = Shown {
            app: "Element".into(),
            summary: "Hi".into(),
            body: String::new(),
        };
        assert!(!forwarded(&own, &[]));
        assert!(forwarded(&chat, &[]));
        assert!(!forwarded(&chat, &["Element".into()]));
    }

    #[test]
    fn updates_replace_in_place_and_the_oldest_make_room() {
        let mut shared = Shared::default();
        let note = |summary: &str| Shown {
            app: "Files".into(),
            summary: summary.into(),
            body: String::new(),
        };
        let (first, gone) = shared.add(&note("Copying"), 100);
        assert!(gone.is_empty());
        // The same app and title soon after is the same notification, updated.
        assert_eq!(shared.add(&note("Copying"), 110).0, first);
        for i in 0..MAX_SHARED - 1 {
            shared.add(&note(&format!("n{i}")), 120);
        }
        let (_, gone) = shared.add(&note("one more"), 130);
        assert_eq!(gone, [first]);
        assert_eq!(shared.expire(130 + LIFETIME.as_secs()).len(), MAX_SHARED);
    }
}
