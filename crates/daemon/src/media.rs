// SPDX-License-Identifier: GPL-3.0-only
use oneconnect_core::{Engine, MediaCommand, MediaStatus};
use std::{
    sync::{Arc, Weak},
    time::Duration,
};

/// Unchanged status is re-sent this often so receivers know it is current.
const HEARTBEAT: Duration = Duration::from_secs(5);

/// Event driven: commands run as soon as they arrive, and the player is read
/// when it reports a change, plus a heartbeat, only while a device may see it.
pub async fn monitor(engine: Weak<Engine>) {
    let Some(first) = engine.upgrade() else {
        return;
    };
    let commands = first.media_command_signal();
    let (_, _, mut changes) = first.subscribe();
    let mut enabled = first.shares_media();
    drop(first);
    let player = Arc::new(tokio::sync::Notify::new());
    let mut watching = false;
    let mut sent_empty = true;
    let mut refresh = enabled;
    loop {
        if enabled && !watching {
            watching = watch(player.clone());
        }
        if refresh {
            let Some(engine) = engine.upgrade() else {
                break;
            };
            if enabled {
                let _ = engine.update_local_media(read().await);
                sent_empty = false;
            } else if !sent_empty {
                let _ = engine.update_local_media(None);
                sent_empty = true;
            }
        }
        refresh = tokio::select! {
            _ = commands.notified() => {
                let Some(engine) = engine.upgrade() else { break };
                for command in engine.take_media_commands() {
                    let error = if engine.media_command_allowed(&command) {
                        control(command.clone()).await.err()
                    } else {
                        Some("Media control has been turned off".into())
                    };
                    engine.finish_media_command(&command, error);
                }
                true
            }
            _ = player.notified() => {
                // Players report several properties at once; read once.
                tokio::time::sleep(Duration::from_millis(100)).await;
                true
            }
            changed = changes.changed() => {
                if changed.is_err() { break }
                let Some(engine) = engine.upgrade() else { break };
                let now = engine.shares_media();
                let turned = now != enabled;
                enabled = now;
                turned
            }
            _ = tokio::time::sleep(HEARTBEAT), if enabled => true,
        };
    }
}

/// Pause what is playing here, for a phone's call; the player to resume.
pub async fn pause_playing() -> Option<String> {
    let status = read().await?;
    if !status.playing || !status.actions.iter().any(|a| a == "pause") {
        return None;
    }
    control(MediaCommand {
        peer_id: String::new(),
        session_id: status.session_id.clone(),
        action: "pause".into(),
        position_ms: 0,
    })
    .await
    .ok()?;
    Some(status.session_id)
}
/// Play again after the call, if the same player is still there.
pub async fn resume(session_id: String) {
    let _ = control(MediaCommand {
        peer_id: String::new(),
        session_id,
        action: "play".into(),
        position_ms: 0,
    })
    .await;
}

#[cfg(windows)]
mod platform {
    use super::*;
    pub(super) use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager as Manager;
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status;
    pub(super) struct Apartment(bool);
    impl Apartment {
        pub(super) fn new() -> Self {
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
/// Subscribe to the system media session's change events. Handlers run on
/// the Windows thread pool and only wake the monitor.
#[cfg(windows)]
fn watch(player: Arc<tokio::sync::Notify>) -> bool {
    use windows::Foundation::TypedEventHandler;
    fn signal<S, A>(player: &Arc<tokio::sync::Notify>) -> TypedEventHandler<S, A>
    where
        S: windows::core::RuntimeType + 'static,
        A: windows::core::RuntimeType + 'static,
    {
        let player = player.clone();
        TypedEventHandler::new(move |_, _| {
            player.notify_one();
            Ok(())
        })
    }
    fn hook(manager: &platform::Manager, player: &Arc<tokio::sync::Notify>) {
        if let Ok(session) = manager.GetCurrentSession() {
            let _ = session.MediaPropertiesChanged(&signal(player));
            let _ = session.PlaybackInfoChanged(&signal(player));
            let _ = session.TimelinePropertiesChanged(&signal(player));
        }
        player.notify_one();
    }
    let (ready, started) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _apartment = platform::Apartment::new();
        let Ok(manager) = platform::Manager::RequestAsync().and_then(|r| r.join()) else {
            let _ = ready.send(false);
            return;
        };
        hook(&manager, &player);
        let rehook = player.clone();
        let subscribed = manager
            .CurrentSessionChanged(&TypedEventHandler::new(
                move |sender: windows::core::Ref<platform::Manager>, _| {
                    if let Some(manager) = sender.as_ref() {
                        hook(manager, &rehook);
                    }
                    Ok(())
                },
            ))
            .is_ok();
        let _ = ready.send(subscribed);
        // The registrations live as long as this thread holds the manager.
        loop {
            std::thread::park();
        }
    });
    started.recv().unwrap_or(false)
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
/// One `playerctl --follow` process reports player changes as lines.
#[cfg(target_os = "linux")]
fn watch(player: Arc<tokio::sync::Notify>) -> bool {
    use tokio::io::AsyncBufReadExt;
    let Ok(mut child) = tokio::process::Command::new("playerctl")
        .args([
            "--follow",
            "metadata",
            "--format",
            "{{playerName}} {{status}} {{xesam:title}} {{xesam:artist}}",
        ])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
    else {
        return false;
    };
    let Some(stdout) = child.stdout.take() else {
        return false;
    };
    tokio::spawn(async move {
        let _child = child;
        let mut lines = tokio::io::BufReader::new(stdout).lines();
        while let Ok(Some(_)) = lines.next_line().await {
            player.notify_one();
        }
    });
    true
}
#[cfg(target_os = "linux")]
async fn read() -> Option<MediaStatus> {
    // One process for name, status, position and metadata.
    let line = playerctl(&[
        "metadata",
        "--format",
        "{{playerName}}\t{{status}}\t{{position}}\t{{mpris:length}}\t{{xesam:title}}\t{{xesam:artist}}",
    ])
    .await
    .ok()?;
    let mut fields = line.split('\t');
    let session = fields.next()?.to_owned();
    let playing = fields.next()? == "Playing";
    let position = fields.next()?.parse::<u64>().unwrap_or(0) / 1000;
    let duration = fields.next()?.parse::<u64>().unwrap_or(0) / 1000;
    let title = fields.next().unwrap_or_default();
    let artist = fields.next().unwrap_or_default();
    if session.is_empty() {
        return None;
    }
    Some(MediaStatus {
        session_id: session,
        title: title.chars().take(250).collect(),
        artist: artist.chars().take(250).collect(),
        playing,
        position_ms: position,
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
fn watch(_: Arc<tokio::sync::Notify>) -> bool {
    false
}
#[cfg(not(any(windows, target_os = "linux")))]
async fn read() -> Option<MediaStatus> {
    None
}
#[cfg(not(any(windows, target_os = "linux")))]
async fn control(_: MediaCommand) -> Result<(), String> {
    Err("Media controls are unavailable on this platform".into())
}
