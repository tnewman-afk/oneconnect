// SPDX-License-Identifier: GPL-3.0-only
//! A bare OneConnect device for trying a phone by hand or from a script. It
//! speaks the real protocol but touches nothing on this computer: no
//! clipboard, screen lock or input, unlike the desktop service.
//!
//!     cargo run -p oneconnect-core --example peer -- STORAGE_DIR PORT
//!
//! Reads one JSON request per line and answers each with one line.
use anyhow::{Context, Result};
use oneconnect_core::{Engine, EngineConfig};
use serde_json::{json, Value};
use std::{io::BufRead, path::PathBuf, sync::Arc};

fn text<'a>(request: &'a Value, key: &str) -> Result<&'a str> {
    request[key]
        .as_str()
        .with_context(|| format!("Missing {key}"))
}

fn answer(engine: &Arc<Engine>, request: &Value) -> Result<Value> {
    let peer = || text(request, "peer");
    Ok(match text(request, "do")? {
        "snapshot" => serde_json::to_value(engine.snapshot())?,
        "connect" => serde_json::to_value(engine.connect_with_receipt(text(request, "address")?)?)?,
        "approve" => {
            engine.approve_pairing(text(request, "request")?)?;
            Value::Null
        }
        "allow" | "block" => {
            engine.set_permission(peer()?, text(request, "feature")?, text(request, "do")?)?;
            Value::Null
        }
        "text" => json!(engine.send_text(
            peer()?,
            text(request, "text")?,
            request["kind"].as_str().unwrap_or("text")
        )?),
        "file" => json!(engine.send_file(peer()?, &PathBuf::from(text(request, "path")?))?),
        "action" => {
            engine.request_action(
                peer()?,
                text(request, "kind")?,
                request["active"].as_bool().unwrap_or(true),
            )?;
            Value::Null
        }
        "open" => json!(engine.open_on_device(peer()?, text(request, "url")?)?),
        "channel" => {
            engine.channel_send(
                peer()?,
                text(request, "channel")?,
                text(request, "key")?,
                request["body"].clone(),
            )?;
            Value::Null
        }
        _ => anyhow::bail!("Unknown request"),
    })
}

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let storage = PathBuf::from(args.next().context("Pass a storage directory")?);
    let port = args.next().context("Pass a port")?.parse()?;
    let engine = Engine::start(EngineConfig {
        receive_dir: storage.join("received"),
        storage_dir: storage.join("state"),
        name: "Studio PC".into(),
        platform: "windows".into(),
        device_type: "desktop".into(),
        port,
        // Loopback only: reached over adb, and never announced on the network.
        bind_address: "127.0.0.1".into(),
        extra_features: [
            "files.folders",
            "ring",
            "lock",
            "open",
            "volume",
            "notifications",
            "input",
            "clipboard",
            "photos",
        ]
        .map(String::from)
        .to_vec(),
        ..Default::default()
    })?;
    println!("{}", json!({ "id": engine.snapshot().local_device.id }));
    for line in std::io::stdin().lock().lines() {
        let reply = serde_json::from_str(&line?)
            .map_err(Into::into)
            .and_then(|request| answer(&engine, &request));
        println!(
            "{}",
            match reply {
                Ok(value) => json!({ "ok": value }),
                Err(error) => json!({ "error": error.to_string() }),
            }
        );
    }
    engine.stop();
    Ok(())
}
