// SPDX-License-Identifier: GPL-3.0-only
//! Focus sync (plan §14, Phase 4, 4.8), phone → PC: while a phone this PC
//! follows is in Do Not Disturb, the desktop host pauses OneConnect's own
//! notifications, and on GNOME system banners are turned off too, then put
//! back as they were. Windows has no public API for Focus and KDE needs a
//! held D-Bus inhibition, so there only OneConnect's notifications pause.
use oneconnect_core::Snapshot;

/// What this PC changed, so it is undone only if it was ours.
#[derive(Default)]
pub struct Focus {
    banners_were: Option<bool>,
}

impl Focus {
    pub async fn apply(&mut self, snapshot: &Snapshot) {
        let wanted = snapshot.follows_focus();
        if wanted && self.banners_were.is_none() {
            // Only banners that were on are turned off, and so put back later.
            if platform::banners().await == Some(true) && platform::set_banners(false).await {
                self.banners_were = Some(true);
            }
        } else if let Some(was) = self.banners_were.filter(|_| !wanted) {
            if platform::set_banners(was).await {
                self.banners_were = None;
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    const KEY: [&str; 2] = ["org.gnome.desktop.notifications", "show-banners"];
    /// GNOME's banner setting, when this desktop has one.
    pub async fn banners() -> Option<bool> {
        let output = tokio::process::Command::new("gsettings")
            .arg("get")
            .args(KEY)
            .output()
            .await
            .ok()?;
        match String::from_utf8_lossy(&output.stdout).trim() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }
    pub async fn set_banners(on: bool) -> bool {
        tokio::process::Command::new("gsettings")
            .arg("set")
            .args(KEY)
            .arg(if on { "true" } else { "false" })
            .status()
            .await
            .is_ok_and(|s| s.success())
    }
}

#[cfg(not(target_os = "linux"))]
mod platform {
    pub async fn banners() -> Option<bool> {
        None
    }
    pub async fn set_banners(_: bool) -> bool {
        false
    }
}
