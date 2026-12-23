// SPDX-License-Identifier: GPL-3.0-only
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The listening port shared by every platform. Saved peer addresses stay
/// valid across restarts, so reconnection does not depend on discovery.
pub const DEFAULT_PORT: u16 = 45454;
/// Ports tried after the preferred one when it is taken by other software.
pub const DEFAULT_PORT_ATTEMPTS: u16 = 10;
pub const DEVICE_TYPES: [&str; 6] = ["phone", "tablet", "laptop", "desktop", "tv", "unknown"];

#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub storage_dir: PathBuf,
    pub receive_dir: PathBuf,
    pub name: String,
    pub platform: String,
    pub device_type: String,
    /// Port 0 binds a random port. Any other port is tried first, then up to
    /// `port_attempts - 1` following ports. The bound port is saved and reused.
    pub port: u16,
    pub port_attempts: u16,
    pub bind_address: String,
    /// Platform features beyond the engine's own, such as "media.share".
    pub extra_features: Vec<String>,
}
impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            storage_dir: PathBuf::from(".oneconnect"),
            receive_dir: PathBuf::from("OneConnect"),
            name: "My device".into(),
            platform: std::env::consts::OS.into(),
            device_type: "unknown".into(),
            port: 0,
            port_attempts: 1,
            bind_address: "0.0.0.0".into(),
            extra_features: vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalDevice {
    pub id: String,
    pub name: String,
    pub platform: String,
    pub device_type: String,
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
/// Why a device is not connected, shown instead of a bare "Offline".
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Presence {
    Connected,
    Connecting,
    Paused,
    Asleep,
    #[default]
    Offline,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Peer {
    pub id: String,
    pub name: String,
    pub platform: String,
    /// Reported by the device itself, never guessed from its platform.
    #[serde(default = "unknown_device_type")]
    pub device_type: String,
    pub address: String,
    pub paired: bool,
    pub online: bool,
    pub last_seen: u64,
    #[serde(default)]
    pub permissions: PeerPermissions,
    #[serde(default)]
    pub battery: Option<RemoteBattery>,
    /// Up to three recent addresses, raced when reconnecting. Persisted.
    #[serde(default)]
    pub addresses: Vec<String>,
    /// Runtime only: never persisted.
    #[serde(default)]
    pub presence: Presence,
    #[serde(default)]
    pub rtt_ms: Option<u32>,
    #[serde(default)]
    pub via: Option<String>,
    /// What this device lets us do, as it last told us. Enforced on its side.
    #[serde(default)]
    pub grants_from_peer: Option<Vec<String>>,
    #[serde(default)]
    pub capabilities: Option<std::collections::BTreeMap<String, u16>>,
}
fn unknown_device_type() -> String {
    "unknown".into()
}
impl Peer {
    /// A device known only by what it says about itself; nothing is granted.
    pub fn unpaired(
        id: &str,
        name: &str,
        platform: &str,
        device_type: &str,
        address: &str,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            platform: platform.into(),
            device_type: device_type.into(),
            address: address.into(),
            paired: false,
            online: false,
            last_seen: 0,
            permissions: PeerPermissions::default(),
            battery: None,
            addresses: vec![],
            presence: Presence::Offline,
            rtt_ms: None,
            via: None,
            grants_from_peer: None,
            capabilities: None,
        }
    }
    /// Keep the most recent first, without duplicates, at most three.
    pub fn remember_address(&mut self, address: &str) {
        self.addresses.retain(|known| known != address);
        self.addresses.insert(0, address.into());
        self.addresses.truncate(3);
        address.clone_into(&mut self.address);
    }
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
    /// With receive_files: ask the person before each file (someone else's device).
    pub ask_files: bool,
    /// Ring this device, lock this computer, keep this computer awake.
    pub ring_device: bool,
    pub lock_device: bool,
    pub keep_awake: bool,
    /// Open web links this device sends, as they arrive.
    pub open_links: bool,
    /// Local only, never a grant: lock this computer when the device leaves.
    pub lock_when_away: bool,
    /// Signal, network, storage and ringer mode (a phone shares these).
    pub share_status: bool,
    /// See and answer notifications; use the touchpad, keyboard and
    /// presenter; run quick actions; see recent photos.
    pub share_notifications: bool,
    pub remote_input: bool,
    pub run_commands: bool,
    pub share_photos: bool,
    /// Local only, never grants: pause media here while the device has a
    /// call, and send it new screenshots taken here.
    pub pause_for_calls: bool,
    pub send_screenshots: bool,
    /// Local only: say when its battery runs low (an automation).
    pub alert_low_battery: bool,
    /// Local only: pause notifications here while it is in Do Not Disturb.
    pub follow_focus: bool,
    /// Local only: show its notifications here only while this PC is in use,
    /// so they pop up on the computer the person is at (4.3 routing).
    pub notes_when_active: bool,
}
impl PeerPermissions {
    /// A new pairing, or forgetting a device, needs fresh consent for
    /// everything beyond the basics.
    pub fn reset_consent(&mut self) {
        let basics = (self.receive_files, self.receive_text);
        *self = Self::default();
        (self.receive_files, self.receive_text) = basics;
    }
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
            ask_files: false,
            ring_device: false,
            lock_device: false,
            keep_awake: false,
            open_links: false,
            lock_when_away: false,
            share_status: false,
            share_notifications: false,
            remote_input: false,
            run_commands: false,
            share_photos: false,
            pause_for_calls: false,
            send_screenshots: false,
            alert_low_battery: false,
            follow_focus: false,
            notes_when_active: false,
        }
    }
}
/// A ring or keep-awake in progress, in either direction. `incoming`: another
/// device is doing it here. An outgoing one with `error` was refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceAction {
    pub id: String,
    pub peer_id: String,
    pub kind: String,
    pub incoming: bool,
    pub since: u64,
    #[serde(default)]
    pub error: Option<String>,
}
/// "Pixel 9 wants to send report.pdf": waiting for Accept or Decline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOffer {
    pub id: String,
    pub peer_id: String,
    pub file_name: String,
    pub size: u64,
    pub offered_at: u64,
    /// For a folder, how many files it holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub files: Option<u32>,
    /// Set when a device that isn't paired offers it as a guest: its name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guest_name: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingRequest {
    pub id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub verification_code: String,
    pub approved_locally: bool,
    /// Made by scanning a pairing code. The code pinned the issuer's identity and
    /// proved the scanner saw its screen, so no code comparison is shown: the
    /// scanner has already consented and the device that showed the code asks
    /// once, by name.
    #[serde(default)]
    pub from_code: bool,
    /// Local dial correlation only. Never supplied by a peer or advertised on the wire.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bluetooth_attempt: Option<String>,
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InvitationMatch {
    pub invitation_id: String,
    pub peer_id: String,
    pub session_id: String,
    pub active: bool,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    /// Local time the transfer started, so Activity can order it with messages.
    #[serde(default)]
    pub started_at: u64,
    /// A sent folder's id: on the folder's own row it equals `id`; on its
    /// files' rows, whose `file_name` is the path inside the folder, it
    /// points to that row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub folder: Option<String>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Message {
    pub id: String,
    pub peer_id: String,
    pub text: String,
    pub kind: String,
    /// Local time sent or received.
    pub received_at: u64,
    /// "receive" or "send".
    #[serde(default = "received")]
    pub direction: String,
    /// For sent items: "sent", "delivered" or "opened".
    #[serde(default)]
    pub delivery: Option<String>,
}
fn received() -> String {
    "receive".into()
}
/// "Ask Pixel 9": another device asks for access that only this device can grant.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GrantRequest {
    pub id: String,
    pub peer_id: String,
    pub feature: String,
    pub requested_at: u64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
    #[serde(default)]
    pub grant_requests: Vec<GrantRequest>,
    #[serde(default)]
    pub file_offers: Vec<FileOffer>,
    #[serde(default)]
    pub actions: Vec<DeviceAction>,
    #[serde(default)]
    pub statuses: Vec<RemoteStatus>,
    /// What other devices share over channels; see channel.rs.
    #[serde(default)]
    pub channels: Vec<ChannelState>,
    /// How long Activity is kept: 0 (until restart), 7 or 30 days.
    #[serde(default = "default_retention")]
    pub history_retention_days: u32,
    /// This device's own groups of paired devices; see groups.rs.
    #[serde(default)]
    pub groups: Vec<DeviceGroup>,
    /// When the window for guests closes (seconds), while it is open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guest_until: Option<u64>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceGroup {
    pub id: String,
    pub name: String,
    /// Paired device ids, in the order they were added.
    pub members: Vec<String>,
}
fn default_retention() -> u32 {
    crate::history::DEFAULT_RETENTION_DAYS
}
impl Snapshot {
    /// Focus sync: a device this one follows is in Do Not Disturb.
    pub fn follows_focus(&self) -> bool {
        self.peers.iter().any(|p| {
            p.permissions.follow_focus
                && self
                    .statuses
                    .iter()
                    .any(|s| s.peer_id == p.id && s.status.dnd == Some(true))
        })
    }
    /// Text, links and clipboard items that arrived from other devices.
    pub fn received_messages(&self) -> Vec<Message> {
        self.messages
            .iter()
            .filter(|m| m.direction == "receive")
            .cloned()
            .collect()
    }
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
/// A phone's signal (0-4 bars), network ("wifi", "cellular", "ethernet" or
/// "none"), storage in bytes and ringer ("normal", "vibrate" or "silent").
/// Each is absent when the phone can't read it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PhoneStatus {
    #[serde(default)]
    pub signal: Option<u8>,
    #[serde(default)]
    pub network: Option<String>,
    #[serde(default)]
    pub storage_free: Option<u64>,
    #[serde(default)]
    pub storage_total: Option<u64>,
    #[serde(default)]
    pub ringer: Option<String>,
    /// Do Not Disturb; only sent to devices that list `status.dnd`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dnd: Option<bool>,
}
/// One piece of state another device shares, such as its volume or one
/// notification. `id` is "peer/channel/key".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelState {
    pub id: String,
    pub peer_id: String,
    pub channel: String,
    pub key: String,
    pub body: serde_json::Value,
    pub updated_at: u64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteStatus {
    pub peer_id: String,
    pub status: PhoneStatus,
    pub updated_at: u64,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SharedItem {
    pub id: String,
    pub name: String,
    pub size: u64,
    pub photo: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteLibrary {
    pub peer_id: String,
    pub request_id: String,
    pub items: Vec<SharedItem>,
    pub next_offset: Option<u32>,
    pub loading: bool,
    pub error: Option<String>,
}
