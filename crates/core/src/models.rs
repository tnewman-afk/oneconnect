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
}
impl Default for PeerPermissions {
    fn default() -> Self {
        Self {
            receive_files: true,
            receive_text: true,
            share_battery: false,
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
}
