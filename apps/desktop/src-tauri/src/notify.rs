// SPDX-License-Identifier: GPL-3.0-only
//! Native notifications that open the screen they describe when clicked, with
//! buttons where a decision fits. Windows raises the toast's Activated event in
//! this process and Linux reports D-Bus ActionInvoked; both work while
//! OneConnect runs in the tray. A click after OneConnect quit only launches it.
use crate::host::{self, Note};
use tauri::AppHandle;

pub fn show(app: &AppHandle, note: Note) {
    platform::show(app, note);
}

/// The body opens the note's screen; a button does its one thing.
fn activated(app: &AppHandle, target: &str, action: Option<&str>) {
    match action.and_then(|action| action.split_once(':')) {
        Some(("accept", offer)) => crate::answer_file_offer_now(app, offer, true),
        Some(("decline", offer)) => crate::answer_file_offer_now(app, offer, false),
        Some(("stopring", peer)) => crate::stop_ringing_now(app, peer),
        Some(("link", message)) => {
            if crate::open_message_link(app, message).is_err() {
                host::open_target(app, target);
            }
        }
        _ => host::open_target(app, target),
    }
}

#[cfg(windows)]
mod platform {
    use super::Note;
    use tauri::AppHandle;
    use tauri_winrt_notification::Toast;

    pub fn show(app: &AppHandle, note: Note) {
        let mut toast = Toast::new(&app_id(app)).title(&note.title);
        if let Some(body) = &note.body {
            toast = toast.text1(body);
        }
        for (label, action) in &note.buttons {
            toast = toast.add_button(label, action);
        }
        let handle = app.clone();
        let target = note.target;
        let _ = toast
            .on_activated(move |action| {
                super::activated(&handle, &target, action.as_deref());
                Ok(())
            })
            .show();
    }

    /// The installed app's identity; a development build borrows PowerShell's,
    /// as the notification plugin does, because it has no Start menu entry.
    fn app_id(app: &AppHandle) -> String {
        let development = tauri::utils::platform::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
            .is_some_and(|dir| {
                dir.ends_with(std::path::Path::new("target").join("debug"))
                    || dir.ends_with(std::path::Path::new("target").join("release"))
            });
        if development {
            Toast::POWERSHELL_APP_ID.to_owned()
        } else {
            app.config().identifier.clone()
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use super::Note;
    use crate::strings::text;
    use tauri::AppHandle;

    pub fn show(app: &AppHandle, note: Note) {
        let mut notification = notify_rust::Notification::new();
        notification
            .appname(&text("app.name", &[]))
            .summary(&note.title)
            .icon("oneconnect-desktop")
            .action("default", &text("action.open", &[]));
        if let Some(body) = &note.body {
            notification.body(body);
        }
        for (label, action) in &note.buttons {
            notification.action(action, label);
        }
        let app = app.clone();
        // Each shown notification waits on its own thread until it is
        // clicked, answered or closed (servers close them when they expire).
        std::thread::spawn(move || {
            let Ok(handle) = notification.show() else {
                return;
            };
            handle.wait_for_action(|action| match action {
                "__closed" => {}
                "default" => super::activated(&app, &note.target, None),
                other => super::activated(&app, &note.target, Some(other)),
            });
        });
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use super::Note;
    use tauri::AppHandle;
    use tauri_plugin_notification::NotificationExt;

    pub fn show(app: &AppHandle, note: Note) {
        let mut builder = app.notification().builder().title(note.title);
        if let Some(body) = note.body {
            builder = builder.body(body);
        }
        let _ = builder.show();
    }
}
