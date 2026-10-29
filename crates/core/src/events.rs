// SPDX-License-Identifier: GPL-3.0-only
//! Revisioned change events. Every state change bumps one monotonic revision
//! and wakes subscribers; each subscriber turns the difference between the
//! snapshot it last delivered and the current one into small, typed upserts.
//! Lists are keyed by identifier, so a consumer that applies a batch in order
//! converges on exactly the engine's snapshot.
use crate::{BatteryStatus, DeviceAction, DeviceGroup, FileOffer, GrantRequest};
use crate::{
    ChannelState, InvitationMatch, LocalDevice, Message, PairingRequest, Peer, RemoteLibrary,
    RemoteMedia, RemoteStatus, SharedItem, Snapshot, Transfer,
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EngineEvent {
    LocalDevice {
        device: LocalDevice,
    },
    LocalBattery {
        status: Option<BatteryStatus>,
    },
    Discovery {
        running: bool,
    },
    ReceiveDirectory {
        path: String,
    },
    InvitationMatch {
        value: Option<InvitationMatch>,
    },
    /// Upsert: profile, presence, battery, grants and capabilities.
    Peer {
        peer: Peer,
    },
    PeerRemoved {
        id: String,
    },
    PairingRequest {
        request: PairingRequest,
    },
    PairingRequestRemoved {
        id: String,
    },
    Transfer {
        transfer: Transfer,
    },
    TransferRemoved {
        id: String,
    },
    Message {
        message: Message,
    },
    MessageRemoved {
        id: String,
    },
    GrantRequest {
        request: GrantRequest,
    },
    GrantRequestRemoved {
        id: String,
    },
    Groups {
        groups: Vec<DeviceGroup>,
    },
    GuestWindow {
        until: Option<u64>,
    },
    SharedItems {
        items: Vec<SharedItem>,
    },
    /// Remote shared files changed: refresh any open view of them.
    Library {
        library: RemoteLibrary,
    },
    LibraryRemoved {
        peer_id: String,
    },
    Media {
        media: RemoteMedia,
    },
    MediaRemoved {
        peer_id: String,
    },
    Status {
        status: RemoteStatus,
    },
    StatusRemoved {
        peer_id: String,
    },
    Channel {
        state: ChannelState,
    },
    ChannelRemoved {
        id: String,
    },
    HistoryRetention {
        days: u32,
    },
    FileOffer {
        offer: FileOffer,
    },
    FileOfferRemoved {
        id: String,
    },
    Action {
        action: DeviceAction,
    },
    ActionRemoved {
        id: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EventBatch {
    pub revision: u64,
    pub events: Vec<EngineEvent>,
}

/// Keyed upserts and removals that turn `before` into `after`, in `after`'s order.
fn keyed<T: PartialEq + Clone>(
    before: &[T],
    after: &[T],
    key: impl Fn(&T) -> &str,
    upsert: impl Fn(T) -> EngineEvent,
    removed: impl Fn(String) -> EngineEvent,
    events: &mut Vec<EngineEvent>,
) {
    for old in before {
        if !after.iter().any(|new| key(new) == key(old)) {
            events.push(removed(key(old).to_owned()));
        }
    }
    for new in after {
        if before.iter().find(|old| key(old) == key(new)) != Some(new) {
            events.push(upsert(new.clone()));
        }
    }
}

pub fn diff(before: &Snapshot, after: &Snapshot) -> Vec<EngineEvent> {
    let mut events = vec![];
    if before.local_device != after.local_device {
        events.push(EngineEvent::LocalDevice {
            device: after.local_device.clone(),
        });
    }
    if before.local_battery != after.local_battery {
        events.push(EngineEvent::LocalBattery {
            status: after.local_battery,
        });
    }
    if before.discovery_running != after.discovery_running {
        events.push(EngineEvent::Discovery {
            running: after.discovery_running,
        });
    }
    if before.receive_directory != after.receive_directory {
        events.push(EngineEvent::ReceiveDirectory {
            path: after.receive_directory.clone(),
        });
    }
    if before.invitation_match != after.invitation_match {
        events.push(EngineEvent::InvitationMatch {
            value: after.invitation_match.clone(),
        });
    }
    if before.history_retention_days != after.history_retention_days {
        events.push(EngineEvent::HistoryRetention {
            days: after.history_retention_days,
        });
    }
    if before.guest_until != after.guest_until {
        events.push(EngineEvent::GuestWindow {
            until: after.guest_until,
        });
    }
    if before.groups != after.groups {
        events.push(EngineEvent::Groups {
            groups: after.groups.clone(),
        });
    }
    if before.shared_items != after.shared_items {
        events.push(EngineEvent::SharedItems {
            items: after.shared_items.clone(),
        });
    }
    keyed(
        &before.peers,
        &after.peers,
        |p| &p.id,
        |peer| EngineEvent::Peer { peer },
        |id| EngineEvent::PeerRemoved { id },
        &mut events,
    );
    keyed(
        &before.pairing_requests,
        &after.pairing_requests,
        |r| &r.id,
        |request| EngineEvent::PairingRequest { request },
        |id| EngineEvent::PairingRequestRemoved { id },
        &mut events,
    );
    keyed(
        &before.transfers,
        &after.transfers,
        |t| &t.id,
        |transfer| EngineEvent::Transfer { transfer },
        |id| EngineEvent::TransferRemoved { id },
        &mut events,
    );
    keyed(
        &before.messages,
        &after.messages,
        |m| &m.id,
        |message| EngineEvent::Message { message },
        |id| EngineEvent::MessageRemoved { id },
        &mut events,
    );
    keyed(
        &before.grant_requests,
        &after.grant_requests,
        |r| &r.id,
        |request| EngineEvent::GrantRequest { request },
        |id| EngineEvent::GrantRequestRemoved { id },
        &mut events,
    );
    keyed(
        &before.file_offers,
        &after.file_offers,
        |o| &o.id,
        |offer| EngineEvent::FileOffer { offer },
        |id| EngineEvent::FileOfferRemoved { id },
        &mut events,
    );
    keyed(
        &before.actions,
        &after.actions,
        |a| &a.id,
        |action| EngineEvent::Action { action },
        |id| EngineEvent::ActionRemoved { id },
        &mut events,
    );
    keyed(
        &before.libraries,
        &after.libraries,
        |l| &l.peer_id,
        |library| EngineEvent::Library { library },
        |peer_id| EngineEvent::LibraryRemoved { peer_id },
        &mut events,
    );
    keyed(
        &before.media,
        &after.media,
        |m| &m.peer_id,
        |media| EngineEvent::Media { media },
        |peer_id| EngineEvent::MediaRemoved { peer_id },
        &mut events,
    );
    keyed(
        &before.statuses,
        &after.statuses,
        |s| &s.peer_id,
        |status| EngineEvent::Status { status },
        |peer_id| EngineEvent::StatusRemoved { peer_id },
        &mut events,
    );
    keyed(
        &before.channels,
        &after.channels,
        |s| &s.id,
        |state| EngineEvent::Channel { state },
        |id| EngineEvent::ChannelRemoved { id },
        &mut events,
    );
    events
}

/// The reference reducer. The desktop and Android stores mirror it; the
/// tests below keep all three honest against the engine's own snapshots.
pub fn apply(snapshot: &mut Snapshot, events: &[EngineEvent]) {
    fn upsert<T>(items: &mut Vec<T>, item: T, key: impl Fn(&T) -> &str) {
        match items.iter().position(|old| key(old) == key(&item)) {
            Some(i) => items[i] = item,
            None => items.push(item),
        }
    }
    for event in events.iter().cloned() {
        match event {
            EngineEvent::LocalDevice { device } => snapshot.local_device = device,
            EngineEvent::LocalBattery { status } => snapshot.local_battery = status,
            EngineEvent::Discovery { running } => snapshot.discovery_running = running,
            EngineEvent::ReceiveDirectory { path } => snapshot.receive_directory = path,
            EngineEvent::InvitationMatch { value } => snapshot.invitation_match = value,
            EngineEvent::SharedItems { items } => snapshot.shared_items = items,
            EngineEvent::Groups { groups } => snapshot.groups = groups,
            EngineEvent::GuestWindow { until } => snapshot.guest_until = until,
            EngineEvent::Peer { peer } => upsert(&mut snapshot.peers, peer, |p| &p.id),
            EngineEvent::PeerRemoved { id } => snapshot.peers.retain(|p| p.id != id),
            EngineEvent::PairingRequest { request } => {
                upsert(&mut snapshot.pairing_requests, request, |r| &r.id)
            }
            EngineEvent::PairingRequestRemoved { id } => {
                snapshot.pairing_requests.retain(|r| r.id != id)
            }
            EngineEvent::Transfer { transfer } => {
                upsert(&mut snapshot.transfers, transfer, |t| &t.id)
            }
            EngineEvent::TransferRemoved { id } => snapshot.transfers.retain(|t| t.id != id),
            EngineEvent::Message { message } => upsert(&mut snapshot.messages, message, |m| &m.id),
            EngineEvent::MessageRemoved { id } => snapshot.messages.retain(|m| m.id != id),
            EngineEvent::GrantRequest { request } => {
                upsert(&mut snapshot.grant_requests, request, |r| &r.id)
            }
            EngineEvent::GrantRequestRemoved { id } => {
                snapshot.grant_requests.retain(|r| r.id != id)
            }
            EngineEvent::Library { library } => {
                upsert(&mut snapshot.libraries, library, |l| &l.peer_id)
            }
            EngineEvent::LibraryRemoved { peer_id } => {
                snapshot.libraries.retain(|l| l.peer_id != peer_id)
            }
            EngineEvent::Media { media } => upsert(&mut snapshot.media, media, |m| &m.peer_id),
            EngineEvent::MediaRemoved { peer_id } => {
                snapshot.media.retain(|m| m.peer_id != peer_id)
            }
            EngineEvent::Status { status } => {
                upsert(&mut snapshot.statuses, status, |s| &s.peer_id)
            }
            EngineEvent::StatusRemoved { peer_id } => {
                snapshot.statuses.retain(|s| s.peer_id != peer_id)
            }
            EngineEvent::Channel { state } => upsert(&mut snapshot.channels, state, |s| &s.id),
            EngineEvent::ChannelRemoved { id } => snapshot.channels.retain(|s| s.id != id),
            EngineEvent::HistoryRetention { days } => snapshot.history_retention_days = days,
            EngineEvent::FileOffer { offer } => upsert(&mut snapshot.file_offers, offer, |o| &o.id),
            EngineEvent::FileOfferRemoved { id } => snapshot.file_offers.retain(|o| o.id != id),
            EngineEvent::Action { action } => upsert(&mut snapshot.actions, action, |a| &a.id),
            EngineEvent::ActionRemoved { id } => snapshot.actions.retain(|a| a.id != id),
        }
    }
}
