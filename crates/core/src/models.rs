// SPDX-License-Identifier: GPL-3.0-only
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub storage_dir: PathBuf,
    pub receive_dir: PathBuf,
    pub name: String,
    pub platform: String,
    pub port: u16,
    pub bind_address: String,
}
impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            storage_dir: PathBuf::from(".oneconnect"),
            receive_dir: PathBuf::from("OneConnect"),
            name: "My device".into(),
            platform: std::env::consts::OS.into(),
            port: 0,
            bind_address: "0.0.0.0".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalDevice {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub port: u16,
}
/// A provider reading. An invalid percentage is rejected at the engine boundary.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BatteryStatus {
    pub level: u8,
    pub charging: bool,
}
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteBattery {
    pub level: u8,
    pub charging: bool,
    /// Local receipt time, never a timestamp chosen by a remote device.
    pub updated_at: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub address: String,
    pub paired: bool,
    pub online: bool,
    pub last_seen: u64,
    #[serde(default)]
    pub permissions: PeerPermissions,
    #[serde(default)]
    pub battery: Option<RemoteBattery>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", default)]
pub struct PeerPermissions {
    pub receive_files: bool,
    pub receive_text: bool,
    pub share_battery: bool,
    pub sync_clipboard: bool,
    pub share_library: bool,
    pub share_media: bool,
}
impl Default for PeerPermissions {
    fn default() -> Self {
        Self {
            receive_files: true,
            receive_text: true,
            share_battery: false,
            sync_clipboard: false,
            share_library: false,
            share_media: false,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingRequest {
    pub id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub verification_code: String,
    pub approved_locally: bool,
}
/// The validated live session created by one outgoing connection attempt.
/// Pairing dialogs must use this request, rather than an unrelated discovery
/// or incoming request which happens to appear first in a snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectReceipt {
    pub peer_id: String,
    pub session_id: String,
    pub pairing_request_id: Option<String>,
    pub paired: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitationMatch {
    pub invitation_id: String,
    pub peer_id: String,
    pub session_id: String,
    pub active: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Transfer {
    pub id: String,
    pub peer_id: String,
    pub file_name: String,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub direction: String,
    pub status: String,
    pub error: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub peer_id: String,
    pub text: String,
    pub kind: String,
    pub received_at: u64,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(default)]
    pub invitation_match: Option<InvitationMatch>,
    pub local_device: LocalDevice,
    pub peers: Vec<Peer>,
    pub pairing_requests: Vec<PairingRequest>,
    pub transfers: Vec<Transfer>,
    pub messages: Vec<Message>,
    pub discovery_running: bool,
    pub receive_directory: String,
    #[serde(default)]
    pub local_battery: Option<BatteryStatus>,
    #[serde(default)]
    pub shared_items: Vec<SharedItem>,
    #[serde(default)]
    pub libraries: Vec<RemoteLibrary>,
    #[serde(default)]
    pub media: Vec<RemoteMedia>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaStatus {
    pub session_id: String,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub actions: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteMedia {
    pub peer_id: String,
    pub status: MediaStatus,
    pub updated_at: u64,
    pub error: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MediaCommand {
    pub peer_id: String,
    pub session_id: String,
    pub action: String,
    pub position_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SharedItem {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub photo: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteLibrary {
    pub peer_id: String,
    pub request_id: String,
    pub items: Vec<SharedItem>,
    pub next_offset: Option<u32>,
    pub loading: bool,
    pub error: Option<String>,
}
