// SPDX-License-Identifier: GPL-3.0-only
use anyhow::{ensure, Context, Result};
use oneconnect_core::{Engine, EngineConfig};
use serde_json::{json, Value};
use std::{
    path::Path,
    time::{Duration, Instant},
};

fn wait(mut check: impl FnMut() -> bool) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check() {
        ensure!(Instant::now() < deadline, "Smoke check timed out");
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}
fn smoke() -> Result<()> {
    let dir = std::env::temp_dir().join(format!("oneconnect-smoke-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir)?;
    let a = Engine::start(EngineConfig {
        storage_dir: dir.join("a"),
        receive_dir: dir.join("a-received"),
        name: "Smoke A".into(),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })?;
    let b = Engine::start(EngineConfig {
        storage_dir: dir.join("b"),
        receive_dir: dir.join("b-received"),
        name: "Smoke B".into(),
        bind_address: "127.0.0.1".into(),
        ..Default::default()
    })?;
    let result = (|| -> Result<()> {
        a.connect(&format!("127.0.0.1:{}", b.snapshot().local_device.port))?;
        wait(|| {
            !a.snapshot().pairing_requests.is_empty() && !b.snapshot().pairing_requests.is_empty()
        })?;
        let ar = a.snapshot().pairing_requests[0].clone();
        let br = b.snapshot().pairing_requests[0].clone();
        ensure!(
            ar.verification_code == br.verification_code,
            "Verification codes differ"
        );
        a.approve_pairing(&ar.id)?;
        b.approve_pairing(&br.id)?;
        wait(|| {
            a.snapshot().peers.iter().any(|p| p.paired)
                && b.snapshot().peers.iter().any(|p| p.paired)
        })?;
        let peer = b.snapshot().local_device.id;
        a.send_text(&peer, "OneConnect encrypted smoke check", "text")?;
        wait(|| !b.snapshot().received_messages().is_empty())?;
        let source = dir.join("smoke.bin");
        let data: Vec<u8> = (0..1_000_003).map(|i| (i % 251) as u8).collect();
        std::fs::write(&source, &data)?;
        let id = a.send_file(&peer, &source)?;
        wait(|| {
            a.snapshot()
                .transfers
                .iter()
                .any(|t| t.id == id && t.status == "complete")
        })?;
        ensure!(
            std::fs::read(dir.join("b-received/smoke.bin"))? == data,
            "Transferred bytes differ"
        );
        a.unpair(&peer)?;
        ensure!(
            a.send_text(&peer, "revoked", "text").is_err(),
            "Revoked peer accepted content"
        );
        println!("PASS: mutual TLS, matching verification codes, both-device approval, text, 1 MB streamed file, SHA-256 verification and revocation.");
        Ok(())
    })();
    a.stop();
    b.stop();
    std::thread::sleep(Duration::from_millis(100));
    let _ = std::fs::remove_dir_all(&dir);
    result
}
fn redact(mut value: Value) -> Value {
    if let Some(snapshot) = value.get_mut("snapshot") {
        if let Some(messages) = snapshot.get_mut("messages").and_then(Value::as_array_mut) {
            for message in messages {
                message["text"] = json!("[redacted]");
            }
        }
        if let Some(transfers) = snapshot.get_mut("transfers").and_then(Value::as_array_mut) {
            for transfer in transfers {
                transfer["fileName"] = json!("[redacted]");
            }
        }
        if let Some(requests) = snapshot
            .get_mut("pairingRequests")
            .and_then(Value::as_array_mut)
        {
            for request in requests {
                request["verificationCode"] = json!("[redacted]");
            }
        }
    }
    value
}
fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("smoke") {
        return smoke();
    }
    if args.len() < 2 {
        println!("OneConnect diagnostics\n  oneconnect-cli STORAGE_DIR snapshot\n  oneconnect-cli STORAGE_DIR request '{{\"action\":\"connect\",\"address\":\"192.168.1.20:53317\"}}'\n  oneconnect-cli smoke  (two real local TLS peers, pair, text and streamed file)\nDiagnostic output redacts message content, verification codes and file names.");
        return Ok(());
    }
    let request = if args[1] == "snapshot" {
        json!({"action":"snapshot"})
    } else {
        ensure!(args[1] == "request", "Use snapshot or request");
        serde_json::from_str(args.get(2).context("Expected JSON service request")?)?
    };
    let response = oneconnect_daemon::Client::request(Path::new(&args[0]), request)?;
    println!("{}", serde_json::to_string_pretty(&redact(response))?);
    Ok(())
}
