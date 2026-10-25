// SPDX-License-Identifier: GPL-3.0-only
use crate::BatteryStatus;
use anyhow::{bail, ensure, Result};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

pub const VERSION: u16 = 4;
pub const CHUNK_SIZE: usize = 64 * 1024;
pub const MAX_FRAME: usize = CHUNK_SIZE + 17;
pub const MAX_FILE_SIZE: u64 = 10 * 1024 * 1024 * 1024;
pub const MAX_TEXT: usize = 32 * 1024;

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub(crate) enum Control {
    Hello {
        version: u16,
        id: String,
        name: String,
        platform: String,
        port: u16,
        paired: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        invitation: Option<crate::invitation::InvitationClaim>,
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
    FileOffer {
        id: String,
        name: String,
        size: u64,
        sha256: String,
    },
    FileAccept {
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
    Ping,
    Pong,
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
