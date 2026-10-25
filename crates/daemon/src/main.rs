// SPDX-License-Identifier: GPL-3.0-only
use anyhow::{Context, Result};
use oneconnect_core::{Engine, EngineConfig};
use std::path::PathBuf;
fn main() -> Result<()> {
    let mut config = EngineConfig::default();
    let mut args = std::env::args().skip(1);
    while let Some(key) = args.next() {
        let value = args.next().context("Expected an argument value")?;
        match key.as_str() {
            "--storage-dir" => config.storage_dir = PathBuf::from(value),
            "--receive-dir" => config.receive_dir = PathBuf::from(value),
            "--name" => config.name = value,
            "--port" => config.port = value.parse()?,
            "--bind-address" => config.bind_address = value,
            _ => anyhow::bail!("Unknown argument"),
        }
    }
    let storage = config.storage_dir.clone();
    let _guard = oneconnect_daemon::DaemonLock::acquire(&storage)?;
    let engine = Engine::start(config)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    oneconnect_daemon::clipboard::monitor(std::sync::Arc::downgrade(&engine));
    let outcome = runtime.block_on(async {
        let media = tokio::spawn(oneconnect_daemon::media::monitor(
            std::sync::Arc::downgrade(&engine),
        ));
        let battery = tokio::spawn(oneconnect_daemon::battery::monitor(
            std::sync::Arc::downgrade(&engine),
        ));
        let result = tokio::select! {
            result = oneconnect_daemon::serve(engine.clone(), &storage) => result,
            _ = tokio::signal::ctrl_c() => Ok(()),
        };
        media.abort();
        let _ = media.await;
        battery.abort();
        let _ = battery.await;
        result
    });
    engine.stop();
    outcome
}
