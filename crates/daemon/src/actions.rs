// SPDX-License-Identifier: GPL-3.0-only
//! Ring, Lock and Keep awake on this computer, for devices allowed to ask.
//! The engine holds the requests; consent is checked again here before acting.
use oneconnect_core::Engine;
use std::{
    sync::Weak,
    time::{Duration, Instant},
};

/// A ring stops on its own after this long (plan §11.2).
pub const RING_LIMIT: Duration = Duration::from_secs(30);

pub async fn monitor(engine: Weak<Engine>) {
    let Some(first) = engine.upgrade() else {
        return;
    };
    let signal = first.action_signal();
    drop(first);
    let mut ringing: Option<(String, Instant, platform::Ring)> = None;
    let mut awake: Option<platform::Awake> = None;
    loop {
        tokio::select! {
            _ = signal.notified() => {}
            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
        let Some(engine) = engine.upgrade() else {
            break;
        };
        for peer in engine.take_lock_requests() {
            let error = if engine.action_allowed(&peer, "lock") {
                platform::lock().await.err()
            } else {
                Some("Not allowed".into())
            };
            engine.finish_lock(&peer, error);
        }
        let incoming: Vec<_> = engine
            .snapshot()
            .actions
            .into_iter()
            .filter(|a| a.incoming && engine.action_allowed(&a.peer_id, &a.kind))
            .collect();
        match incoming.iter().find(|a| a.kind == "ring") {
            Some(action) if ringing.is_none() => {
                ringing = Some((
                    action.peer_id.clone(),
                    Instant::now(),
                    platform::Ring::start(),
                ));
            }
            None => ringing = None,
            _ => {}
        }
        if let Some((peer, started, _)) = &ringing {
            if started.elapsed() >= RING_LIMIT {
                engine.stop_action(peer, "ring");
                ringing = None;
            }
        }
        let keep = incoming.iter().any(|a| a.kind == "awake");
        if keep && awake.is_none() {
            awake = platform::Awake::start();
        } else if !keep {
            awake = None;
        }
    }
}

#[cfg(windows)]
mod platform {
    use windows_sys::Win32::{
        Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_FILENAME, SND_LOOP, SND_NODEFAULT},
        System::{
            Power::{
                SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED,
            },
            Shutdown::LockWorkStation,
        },
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// The Windows alarm sound, looping until dropped.
    pub struct Ring;
    impl Ring {
        pub fn start() -> Self {
            let windows = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
            let alarm = wide(&format!(r"{windows}\Media\Alarm01.wav"));
            let alias = wide("SystemExclamation");
            // SAFETY: both strings are NUL-terminated and outlive the calls; async
            // playback copies what it needs before returning.
            unsafe {
                if PlaySoundW(
                    alarm.as_ptr(),
                    std::ptr::null_mut(),
                    SND_FILENAME | SND_ASYNC | SND_LOOP | SND_NODEFAULT,
                ) == 0
                {
                    PlaySoundW(
                        alias.as_ptr(),
                        std::ptr::null_mut(),
                        SND_ALIAS | SND_ASYNC | SND_LOOP,
                    );
                }
            }
            Ring
        }
    }
    impl Drop for Ring {
        fn drop(&mut self) {
            // SAFETY: a null sound stops this process's playback.
            unsafe {
                PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
            }
        }
    }

    /// The execution state belongs to a thread, so one thread holds it until dropped.
    pub struct Awake(Option<std::sync::mpsc::Sender<()>>);
    impl Awake {
        pub fn start() -> Option<Self> {
            let (stop, wait) = std::sync::mpsc::channel::<()>();
            std::thread::Builder::new()
                .name("oneconnect-keep-awake".into())
                .spawn(move || {
                    // SAFETY: plain flag calls on this thread.
                    unsafe {
                        SetThreadExecutionState(
                            ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED,
                        )
                    };
                    let _ = wait.recv();
                    unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
                })
                .ok()?;
            Some(Awake(Some(stop)))
        }
    }
    impl Drop for Awake {
        fn drop(&mut self) {
            if let Some(stop) = self.0.take() {
                let _ = stop.send(());
            }
        }
    }

    pub async fn lock() -> Result<(), String> {
        tokio::task::spawn_blocking(|| {
            // SAFETY: no arguments; fails only outside an interactive session.
            (unsafe { LockWorkStation() } != 0)
                .then_some(())
                .ok_or_else(|| "Couldn't lock this PC".to_owned())
        })
        .await
        .map_err(|_| "Couldn't lock this PC".to_owned())?
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use tokio::process::Command;

    const ALARMS: [&str; 2] = [
        "/usr/share/sounds/freedesktop/stereo/alarm-clock-elapsed.oga",
        "/usr/share/sounds/freedesktop/stereo/bell.oga",
    ];

    /// Plays the desktop's alarm sound again and again until dropped.
    pub struct Ring(tokio::task::JoinHandle<()>);
    impl Ring {
        pub fn start() -> Self {
            Ring(tokio::spawn(async {
                let sound = ALARMS
                    .into_iter()
                    .find(|p| std::path::Path::new(p).exists());
                loop {
                    let played = match sound {
                        Some(path) => {
                            Command::new("paplay")
                                .arg(path)
                                .kill_on_drop(true)
                                .status()
                                .await
                        }
                        None => {
                            Command::new("canberra-gtk-play")
                                .args(["-i", "alarm-clock-elapsed"])
                                .kill_on_drop(true)
                                .status()
                                .await
                        }
                    };
                    if played.is_err() {
                        // No player at all: the notification is the only signal.
                        return;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
                }
            }))
        }
    }
    impl Drop for Ring {
        fn drop(&mut self) {
            self.0.abort();
        }
    }

    /// A systemd inhibitor held by a child process, released when dropped.
    pub struct Awake {
        // Held, not read: dropping it kills the inhibitor (kill_on_drop).
        _inhibitor: tokio::process::Child,
    }
    impl Awake {
        pub fn start() -> Option<Self> {
            Command::new("systemd-inhibit")
                .args([
                    "--what=idle:sleep",
                    "--who=OneConnect",
                    "--why=A connected device asked to keep this computer awake",
                    "--mode=block",
                    "sleep",
                    "infinity",
                ])
                .kill_on_drop(true)
                .spawn()
                .ok()
                .map(|child| Awake { _inhibitor: child })
        }
    }

    pub async fn lock() -> Result<(), String> {
        for (program, args) in [
            ("loginctl", &["lock-session"][..]),
            ("xdg-screensaver", &["lock"][..]),
        ] {
            if Command::new(program)
                .args(args)
                .status()
                .await
                .is_ok_and(|s| s.success())
            {
                return Ok(());
            }
        }
        Err("Couldn't lock this computer".into())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    pub struct Ring;
    impl Ring {
        pub fn start() -> Self {
            Ring
        }
    }
    pub struct Awake;
    impl Awake {
        pub fn start() -> Option<Self> {
            None
        }
    }
    pub async fn lock() -> Result<(), String> {
        Err("Locking isn't supported on this system".into())
    }
}
