// SPDX-License-Identifier: GPL-3.0-only
use anyhow::{Context, Result};
use oneconnect_core::{Engine, EngineConfig};
use std::path::PathBuf;
fn main() -> Result<()> {
    let mut config = EngineConfig {
        port: oneconnect_core::DEFAULT_PORT,
        port_attempts: oneconnect_core::DEFAULT_PORT_ATTEMPTS,
        ..EngineConfig::default()
    };
    let mut name = None;
    let mut device_type = None;
    let mut args = std::env::args().skip(1);
    while let Some(key) = args.next() {
        let value = args.next().context("Expected an argument value")?;
        match key.as_str() {
            "--storage-dir" => config.storage_dir = PathBuf::from(value),
            "--receive-dir" => config.receive_dir = PathBuf::from(value),
            "--name" => name = Some(value),
            "--device-type" => device_type = Some(value),
            // An explicit port is exact, so fixtures and scripts stay predictable.
            "--port" => {
                config.port = value.parse()?;
                config.port_attempts = 1;
            }
            "--bind-address" => config.bind_address = value,
            _ => anyhow::bail!("Unknown argument"),
        }
    }
    config.extra_features = [
        // Received folders open from Activity (received_path accepts their paths).
        "files.folders",
        "battery.share",
        "media.share",
        "clipboard.sync",
        "ring",
        "lock",
        "awake",
        "open",
        "volume",
        "calls",
        "notifications",
        "input",
        "commands",
        "folders",
        "photos",
        "input.share",
        "commands.share",
        // Linux shares other apps' notifications with devices allowed to see them.
        #[cfg(target_os = "linux")]
        "notifications.share",
        "clipboard",
        // A tablet's pen (4.6), allowed with the input grant.
        "pen",
    ]
    .map(String::from)
    .to_vec();
    config.name = name.unwrap_or_else(oneconnect_daemon::device::friendly_name);
    config.device_type =
        device_type.unwrap_or_else(|| oneconnect_daemon::device::device_type().into());
    let storage = config.storage_dir.clone();
    let _guard = oneconnect_daemon::DaemonLock::acquire(&storage)?;
    let engine = Engine::start(config)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    oneconnect_daemon::clipboard::monitor(std::sync::Arc::downgrade(&engine));
    // Tell devices before sleeping; after resume or a network change, dial at once.
    {
        let asleep = std::sync::Arc::downgrade(&engine);
        let awake = std::sync::Arc::downgrade(&engine);
        oneconnect_daemon::system::watch_sleep(
            move || {
                if let Some(engine) = asleep.upgrade() {
                    engine.going_to_sleep();
                }
            },
            move || {
                if let Some(engine) = awake.upgrade() {
                    engine.network_changed();
                }
            },
        );
        let network = std::sync::Arc::downgrade(&engine);
        oneconnect_daemon::system::watch_network(oneconnect_daemon::system::debounce(
            std::time::Duration::from_millis(500),
            move || {
                if let Some(engine) = network.upgrade() {
                    engine.network_changed();
                }
            },
        ));
    }
    let outcome = runtime.block_on(async {
        let media = tokio::spawn(oneconnect_daemon::media::monitor(
            std::sync::Arc::downgrade(&engine),
        ));
        let battery = tokio::spawn(oneconnect_daemon::battery::monitor(
            std::sync::Arc::downgrade(&engine),
        ));
        let actions = tokio::spawn(oneconnect_daemon::actions::monitor(
            std::sync::Arc::downgrade(&engine),
        ));
        let notes = tokio::spawn(oneconnect_daemon::notes::monitor(
            std::sync::Arc::downgrade(&engine),
        ));
        let share = tokio::spawn(oneconnect_daemon::share::monitor(
            std::sync::Arc::downgrade(&engine),
        ));
        let bluetooth = tokio::spawn(oneconnect_daemon::bluetooth::monitor(
            std::sync::Arc::downgrade(&engine),
        ));
        let channels = tokio::spawn(oneconnect_daemon::channels::monitor(
            std::sync::Arc::downgrade(&engine),
            storage.clone(),
        ));
        let result = tokio::select! {
            result = oneconnect_daemon::serve(engine.clone(), &storage) => result,
            _ = tokio::signal::ctrl_c() => Ok(()),
        };
        media.abort();
        let _ = media.await;
        battery.abort();
        let _ = battery.await;
        actions.abort();
        let _ = actions.await;
        channels.abort();
        let _ = channels.await;
        notes.abort();
        let _ = notes.await;
        share.abort();
        let _ = share.await;
        bluetooth.abort();
        let _ = bluetooth.await;
        result
    });
    engine.stop();
    outcome
}
