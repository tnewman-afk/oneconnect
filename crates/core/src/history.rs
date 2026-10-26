// SPDX-License-Identifier: GPL-3.0-only
//! Activity kept across restarts (plan §6.5). The file is sealed with
//! ChaCha20-Poly1305 under a key derived from this device's identity key,
//! which the platform already protects (DPAPI on Windows, the Android
//! Keystore vault, a private file elsewhere). Clipboard items and transfers
//! still in progress are never stored. Retention: until restart, 7 or 30 days.
use crate::{Message, Snapshot, Transfer};
use anyhow::{ensure, Context, Result};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const RETENTION_CHOICES: [u32; 3] = [0, 7, 30];
pub const DEFAULT_RETENTION_DAYS: u32 = 7;
const FILE: &str = "history.bin";
const RETENTION_FILE: &str = "history-retention.txt";
const MAGIC: &[u8; 4] = b"OCH1";

#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Stored {
    pub messages: Vec<Message>,
    pub transfers: Vec<Transfer>,
}

fn key(identity_key: &[u8]) -> LessSafeKey {
    let digest = Sha256::new()
        .chain_update(b"oneconnect activity history v1\0")
        .chain_update(identity_key)
        .finalize();
    LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, &digest).expect("32-byte key"))
}

pub(crate) fn seal(identity_key: &[u8], plaintext: &[u8]) -> Result<Vec<u8>> {
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce)
        .ok()
        .context("No randomness for history")?;
    let mut sealed = plaintext.to_vec();
    key(identity_key)
        .seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(MAGIC),
            &mut sealed,
        )
        .ok()
        .context("Seal history")?;
    Ok([MAGIC.as_slice(), &nonce, &sealed].concat())
}

pub(crate) fn open(identity_key: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    ensure!(
        data.len() > MAGIC.len() + NONCE_LEN && data.starts_with(MAGIC),
        "Unknown history format"
    );
    let nonce = Nonce::try_assume_unique_for_key(&data[MAGIC.len()..MAGIC.len() + NONCE_LEN])
        .ok()
        .context("History nonce")?;
    let mut sealed = data[MAGIC.len() + NONCE_LEN..].to_vec();
    let plain = key(identity_key)
        .open_in_place(nonce, Aad::from(MAGIC), &mut sealed)
        .ok()
        .context("History could not be opened with this device's key")?;
    Ok(plain.to_vec())
}

pub(crate) fn read_retention(dir: &Path) -> u32 {
    std::fs::read_to_string(dir.join(RETENTION_FILE))
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .filter(|days| RETENTION_CHOICES.contains(days))
        .unwrap_or(DEFAULT_RETENTION_DAYS)
}

pub(crate) fn write_retention(dir: &Path, days: u32) -> Result<()> {
    ensure!(
        RETENTION_CHOICES.contains(&days),
        "Keep Activity until restart, 7 days or 30 days"
    );
    crate::security::atomic_write(&dir.join(RETENTION_FILE), days.to_string().as_bytes())
}

fn finished(transfer: &Transfer) -> bool {
    ["complete", "failed", "cancelled"].contains(&transfer.status.as_str())
}

/// The part of the snapshot worth keeping, newest within the retention window.
pub(crate) fn select(snapshot: &Snapshot, retention_days: u32, now: u64) -> Stored {
    let oldest = now.saturating_sub(u64::from(retention_days) * 86_400);
    Stored {
        messages: snapshot
            .messages
            .iter()
            .filter(|m| !m.kind.starts_with("clipboard") && m.received_at >= oldest)
            .cloned()
            .collect(),
        transfers: snapshot
            .transfers
            .iter()
            .filter(|t| finished(t) && t.started_at >= oldest)
            .cloned()
            .collect(),
    }
}

/// Stored Activity, or nothing when retention is "until restart" or the file
/// can't be opened (for example after the identity key changed).
pub(crate) fn load(dir: &Path, identity_key: &[u8], now: u64) -> Stored {
    let retention = read_retention(dir);
    if retention == 0 {
        let _ = std::fs::remove_file(dir.join(FILE));
        return Stored::default();
    }
    let Ok(data) = std::fs::read(dir.join(FILE)) else {
        return Stored::default();
    };
    let Ok(stored) =
        open(identity_key, &data).and_then(|plain| Ok(serde_json::from_slice::<Stored>(&plain)?))
    else {
        return Stored::default();
    };
    let oldest = now.saturating_sub(u64::from(retention) * 86_400);
    Stored {
        messages: stored
            .messages
            .into_iter()
            .filter(|m| m.received_at >= oldest)
            .collect(),
        transfers: stored
            .transfers
            .into_iter()
            .filter(|t| finished(t) && t.started_at >= oldest)
            .collect(),
    }
}

pub(crate) fn save(dir: &Path, identity_key: &[u8], stored: &Stored) -> Result<()> {
    if stored.messages.is_empty() && stored.transfers.is_empty() {
        match std::fs::remove_file(dir.join(FILE)) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => return Ok(()),
        }
    }
    let sealed = seal(identity_key, &serde_json::to_vec(stored)?)?;
    crate::security::atomic_write(&dir.join(FILE), &sealed)
}

pub(crate) fn clear(dir: &Path) -> Result<()> {
    match std::fs::remove_file(dir.join(FILE)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}
