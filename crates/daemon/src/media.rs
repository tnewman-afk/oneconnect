// SPDX-License-Identifier: GPL-3.0-only
use oneconnect_core::{Engine, MediaCommand, MediaStatus};
use std::{sync::Weak, time::Duration};

pub async fn monitor(engine: Weak<Engine>) {
    let mut ticks = tokio::time::interval(Duration::from_millis(500));
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut refresh = 0;
    loop {
        ticks.tick().await;
        let Some(engine) = engine.upgrade() else {
            break;
        };
        let enabled = engine
            .snapshot()
            .peers
            .iter()
            .any(|p| p.paired && p.online && p.permissions.share_media);
        if refresh == 0 {
            let status = if enabled { read().await } else { None };
            let _ = engine.update_local_media(status);
        }
        refresh = (refresh + 1) % 2;
        for command in engine.take_media_commands() {
            let error = if engine.media_command_allowed(&command) {
                control(command.clone()).await.err()
            } else {
                Some("Media control has been turned off".into())
            };
            engine.finish_media_command(&command, error);
            refresh = 0;
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::*;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    struct Apartment(bool);
    impl Apartment {
        fn new() -> Self {
            Self(unsafe {
                windows::Win32::System::WinRT::RoInitialize(
                    windows::Win32::System::WinRT::RO_INIT_MULTITHREADED,
                )
                .is_ok()
            })
        }
    }
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { windows::Win32::System::WinRT::RoUninitialize() };
            }
        }
    }
    pub fn read() -> Option<MediaStatus> {
        let _apartment = Apartment::new();
        let session = Manager::RequestAsync()
            .ok()?
            .join()
            .ok()?
            .GetCurrentSession()
            .ok()?;
        let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let timeline = session.GetTimelineProperties().ok()?;
        let playback = session.GetPlaybackInfo().ok()?;
        let controls = playback.Controls().ok()?;
        let mut actions = vec![];
        for (action, enabled) in [
            ("play", controls.IsPlayEnabled()),
            ("pause", controls.IsPauseEnabled()),
            ("next", controls.IsNextEnabled()),
            ("previous", controls.IsPreviousEnabled()),
            ("seek", controls.IsPlaybackPositionEnabled()),
        ] {
            if enabled.unwrap_or(false) {
                actions.push(action.into());
            }
        }
        Some(MediaStatus {
            session_id: session.SourceAppUserModelId().ok()?.to_string(),
            title: properties
                .Title()
                .ok()?
                .to_string()
                .chars()
                .take(250)
                .collect(),
            artist: properties
                .Artist()
                .ok()?
                .to_string()
                .chars()
                .take(250)
                .collect(),
            playing: playback.PlaybackStatus().ok()? == Status::Playing,
            position_ms: (timeline.Position().ok()?.Duration.max(0) / 10000) as u64,
            duration_ms: (timeline.EndTime().ok()?.Duration.max(0) / 10000) as u64,
            actions,
        })
    }
    pub fn control(command: MediaCommand) -> Result<(), String> {
        let _apartment = Apartment::new();
        let result = (|| -> windows::core::Result<bool> {
            let manager = Manager::RequestAsync()?.join()?;
            let session = manager.GetCurrentSession()?;
            if session.SourceAppUserModelId()? != command.session_id.as_str() {
                return Ok(false);
            }
            match command.action.as_str() {
                "play" => session.TryPlayAsync()?.join(),
                "pause" => session.TryPauseAsync()?.join(),
                "next" => session.TrySkipNextAsync()?.join(),
                "previous" => session.TrySkipPreviousAsync()?.join(),
                "seek" => session
                    .TryChangePlaybackPositionAsync(
                        command.position_ms.saturating_mul(10000) as i64
                    )?
                    .join(),
                _ => Ok(false),
            }
        })();
        if result.unwrap_or(false) {
            Ok(())
        } else {
            Err("The player could not perform that action".into())
        }
    }
}
#[cfg(windows)]
async fn read() -> Option<MediaStatus> {
    tokio::task::spawn_blocking(platform::read)
        .await
        .ok()
        .flatten()
}
#[cfg(windows)]
async fn control(command: MediaCommand) -> Result<(), String> {
    tokio::task::spawn_blocking(move || platform::control(command))
        .await
        .map_err(|_| "Media control failed".to_owned())?
}

#[cfg(target_os = "linux")]
async fn playerctl(args: &[&str]) -> Result<String, String> {
    let output = tokio::time::timeout(
        Duration::from_secs(2),
        tokio::process::Command::new("playerctl")
            .args(args)
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "Media player did not respond")?
    .map_err(|_| "Install playerctl to control Linux media")?;
    if !output.status.success() || output.stdout.len() > 8192 {
        return Err("No supported media player is available".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
#[cfg(target_os = "linux")]
async fn read() -> Option<MediaStatus> {
    let session = playerctl(&["--list-all"])
        .await
        .ok()?
        .lines()
        .next()?
        .to_owned();
    let title = playerctl(&["--player", &session, "metadata", "xesam:title"])
        .await
        .unwrap_or_default();
    let artist = playerctl(&["--player", &session, "metadata", "xesam:artist"])
        .await
        .unwrap_or_default();
    let duration = playerctl(&["--player", &session, "metadata", "mpris:length"])
        .await
        .unwrap_or_default()
        .parse::<u64>()
        .unwrap_or(0)
        / 1000;
    let position = playerctl(&["--player", &session, "position"])
        .await
        .ok()?
        .parse::<f64>()
        .ok()?;
    let playing = playerctl(&["--player", &session, "status"]).await.ok()? == "Playing";
    Some(MediaStatus {
        session_id: session,
        title: title.chars().take(250).collect(),
        artist: artist.chars().take(250).collect(),
        playing,
        position_ms: (position.max(0.0) * 1000.0) as u64,
        duration_ms: duration,
        actions: vec![
            "play".into(),
            "pause".into(),
            "next".into(),
            "previous".into(),
            "seek".into(),
        ],
    })
}
#[cfg(target_os = "linux")]
async fn control(command: MediaCommand) -> Result<(), String> {
    let position = format!("{:.3}", command.position_ms as f64 / 1000.0);
    let action = if command.action == "seek" {
        "position"
    } else {
        command.action.as_str()
    };
    let mut args = vec!["--player", &command.session_id, action];
    if command.action == "seek" {
        args.push(&position);
    }
    playerctl(&args).await.map(|_| ())
}
#[cfg(not(any(windows, target_os = "linux")))]
async fn read() -> Option<MediaStatus> {
    None
}
#[cfg(not(any(windows, target_os = "linux")))]
async fn control(_: MediaCommand) -> Result<(), String> {
    Err("Media controls are unavailable on this platform".into())
}
