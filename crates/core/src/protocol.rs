// SPDX-License-Identifier: GPL-3.0-only
use crate::BatteryStatus;
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const VERSION: u16 = 5;
pub const ALPN: &[u8] = b"oneconnect/5";
pub const CHUNK_SIZE: usize = 64 * 1024;
pub const MAX_FRAME: usize = CHUNK_SIZE + 17;
pub const MAX_FILE_SIZE: u64 = 10 * 1024 * 1024 * 1024;
pub const MAX_TEXT: usize = 32 * 1024;

#[derive(Debug, Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Control {
    Hello {
        version: u16,
        id: String,
        name: String,
        platform: String,
        device_type: String,
        port: u16,
        paired: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        invitation: Option<crate::invitation::InvitationClaim>,
        /// A one-off guest send (guest.rs); only ever sent when true.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        guest: bool,
    },
    PairApprove {
        session: String,
    },
    InvitationAccepted {
        id: String,
        session: String,
    },
    PairReject {
        session: String,
    },
    Unpair,
    /// Sent after the identity exchange and on every local change, so a rename
    /// reaches connected devices without waiting for a reconnect.
    Profile {
        name: String,
        device_type: String,
        revision: u64,
    },
    Text {
        id: String,
        text: String,
        kind: String,
    },
    Battery {
        status: Option<BatteryStatus>,
    },
    LibraryList {
        id: String,
        offset: u32,
    },
    LibraryPage {
        id: String,
        items: Vec<crate::SharedItem>,
        next_offset: Option<u32>,
        error: Option<String>,
    },
    LibraryDownload {
        id: String,
        item_id: String,
    },
    LibraryResult {
        id: String,
        error: Option<String>,
    },
    Media {
        status: Option<crate::MediaStatus>,
    },
    MediaCommand {
        session_id: String,
        action: String,
        position_ms: u64,
    },
    MediaResult {
        error: Option<String>,
    },
    /// Only sent to devices that list `status`.
    PhoneStatus {
        status: Option<crate::PhoneStatus>,
    },
    /// Only sent to devices that list `channel`; see channel.rs.
    Channel {
        channel: String,
        key: String,
        op: String,
        #[serde(default)]
        body: serde_json::Value,
    },
    FileOffer {
        id: String,
        name: String,
        size: u64,
        sha256: String,
    },
    FileAccept {
        id: String,
    },
    /// Accepts a file the receiver already holds `offset` bytes of. Sent
    /// only to devices that list `files.resume`.
    FileResume {
        id: String,
        offset: u64,
    },
    /// A folder, answered like a file offer. Sent only to devices that list
    /// `files.folders`; see folders.rs.
    FolderOffer {
        id: String,
        name: String,
        files: u32,
        size: u64,
    },
    /// One file of an accepted folder, at `path` inside it.
    FolderFile {
        id: String,
        folder: String,
        path: String,
        size: u64,
        sha256: String,
    },
    /// The receiver is asking its owner; wait for FileAccept or FileResult.
    FileWaiting {
        id: String,
    },
    FileEnd {
        id: String,
    },
    FileResult {
        id: String,
        ok: bool,
        error: Option<String>,
    },
    Cancel {
        id: String,
    },
    /// Liveness and round-trip time. The nonce pairs each reply with its probe.
    Ping {
        nonce: u64,
    },
    Pong {
        nonce: u64,
    },
    /// What this build and platform can do, sent once after authorization.
    Capabilities {
        features: std::collections::BTreeMap<String, u16>,
    },
    /// What this device currently allows the peer to do. Sent after
    /// authorization and on every change; enforcement stays with the sender.
    Grants {
        allowed: Vec<String>,
        revision: u64,
    },
    /// "Ask Pixel 9": request access that only the receiving device can grant.
    GrantRequest {
        feature: String,
    },
    /// A graceful disconnect, so the peer can say why at once.
    Bye {
        reason: String,
    },
    /// Ring, lock or keep awake (see actions.rs); only to devices that list `kind`.
    Action {
        kind: String,
        active: bool,
        /// `open`: the id of the link message just sent. Only sent to devices listing `open`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        value: Option<String>,
    },
    ActionState {
        kind: String,
        active: bool,
        error: Option<String>,
    },
    /// Receipts for text, links and clipboard.
    Delivered {
        id: String,
    },
    Opened {
        id: String,
    },
}
pub(crate) enum Frame {
    Control(Control),
    Chunk { id: uuid::Uuid, data: Vec<u8> },
}

pub(crate) async fn read_frame<R: AsyncRead + Unpin>(r: &mut R) -> Result<Frame> {
    let len = r.read_u32().await? as usize;
    ensure!((2..=MAX_FRAME).contains(&len), "Invalid frame length");
    let mut buf = vec![0; len];
    r.read_exact(&mut buf).await?;
    match buf[0] {
        1 => {
            ensure!(len <= CHUNK_SIZE, "Control frame too large");
            Ok(Frame::Control(serde_json::from_slice(&buf[1..])?))
        }
        2 => {
            ensure!(len >= 17, "Truncated file chunk");
            Ok(Frame::Chunk {
                id: uuid::Uuid::from_slice(&buf[1..17])?,
                data: buf[17..].to_vec(),
            })
        }
        _ => bail!("Unknown frame type"),
    }
}
/// Test peers read past the announcements every authorized session begins with.
#[cfg(test)]
pub(crate) async fn read_frame_skipping_announcements<R: AsyncRead + Unpin>(
    r: &mut R,
) -> Result<Frame> {
    loop {
        match read_frame(r).await? {
            Frame::Control(
                Control::Capabilities { .. } | Control::Grants { .. } | Control::Ping { .. },
            ) => continue,
            frame => return Ok(frame),
        }
    }
}
pub(crate) async fn write_frame<W: AsyncWrite + Unpin>(w: &mut W, f: Frame) -> Result<()> {
    let payload = match f {
        Frame::Control(c) => {
            let mut v = vec![1];
            v.extend(serde_json::to_vec(&c)?);
            v
        }
        Frame::Chunk { id, data } => {
            let mut v = Vec::with_capacity(17 + data.len());
            v.push(2);
            v.extend(id.as_bytes());
            v.extend(data);
            v
        }
    };
    ensure!(payload.len() <= MAX_FRAME, "Frame too large");
    w.write_u32(payload.len() as u32).await?;
    w.write_all(&payload).await?;
    w.flush().await?;
    Ok(())
}

pub fn validate_file_name(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty() && name.len() <= 240,
        "Invalid file name length"
    );
    ensure!(!name.ends_with(['.', ' ']), "Invalid file name ending");
    ensure!(
        name != "."
            && name != ".."
            && !name
                .chars()
                .any(|c| c.is_control() || "<>:\"/\\|?*".contains(c)),
        "Unsafe file name"
    );
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    ensure!(
        ![
            "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
            "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9"
        ]
        .contains(&stem.as_str()),
        "Reserved file name"
    );
    Ok(())
}
