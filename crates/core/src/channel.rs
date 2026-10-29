// SPDX-License-Identifier: GPL-3.0-only
//! Channels: small typed-by-the-platform messages for features whose
//! payloads only the platforms understand (volume, notifications, input,
//! quick actions, folders, photos). The engine owns delivery and consent:
//! a channel is only used with a device that lists it as a capability, and
//! each channel belongs to one grant.
//!
//! * State (`set`/`remove`) is what this device shares: sent only to devices
//!   it granted, kept by receivers in `Snapshot::channels` until removed, the
//!   grant is withdrawn or the device leaves.
//! * Messages (`send`) are requests or replies. They reach the platform with
//!   `granted` saying whether this device allowed the sender; anything that
//!   acts on this device must require it.
#[cfg(test)]
#[path = "channel_tests.rs"]
mod tests;
use super::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Each channel and the grant that allows it.
pub const CHANNELS: [(&str, &str); 9] = [
    ("volume", "media"),
    ("calls", "media"),
    ("notifications", "notifications"),
    ("input", "input"),
    ("commands", "commands"),
    ("folders", "library"),
    ("photos", "photos"),
    ("clipboard", "clipboard"),
    // A tablet's pen on a PC (4.6), under the same grant as the touchpad.
    ("pen", "input"),
];
const MAX_BODY: usize = 48 * 1024;
const MAX_KEY: usize = 200;
const MAX_STATE_PER_PEER: usize = 400;
const MAX_INBOX: usize = 256;

pub(crate) fn grant_of(channel: &str) -> Option<&'static str> {
    CHANNELS
        .iter()
        .find(|(c, _)| *c == channel)
        .map(|(_, grant)| *grant)
}
/// Grants that only make sense with a device that has one of their channels.
pub(crate) fn needs_channel(grant: &str) -> bool {
    ["notifications", "input", "commands", "photos"].contains(&grant)
}
fn valid(channel: &str, key: &str, body: &Value) -> Result<()> {
    ensure!(grant_of(channel).is_some(), "Unknown channel");
    ensure!(
        !key.is_empty() && key.len() <= MAX_KEY && !key.chars().any(char::is_control),
        "Invalid channel key"
    );
    ensure!(
        serde_json::to_vec(body)?.len() <= MAX_BODY,
        "Too much data for one message"
    );
    Ok(())
}
fn lists(peer: Option<&Peer>, channel: &str) -> bool {
    peer.and_then(|p| p.capabilities.as_ref())
        .is_some_and(|c| c.contains_key(channel))
}

/// A request or reply from another device, for the platform to handle.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChannelMessage {
    pub peer_id: String,
    pub channel: String,
    pub key: String,
    pub body: Value,
    /// This device allowed the sender this channel's grant.
    pub granted: bool,
}

impl Engine {
    fn grants_to(state: &State, peer: &str, channel: &str) -> bool {
        let grant = grant_of(channel).unwrap_or_default();
        state
            .trusted
            .get(peer)
            .is_some_and(|p| granted(&p.permissions).iter().any(|g| g == grant))
    }
    fn granted_by(state: &State, peer: &str, channel: &str) -> bool {
        let grant = grant_of(channel).unwrap_or_default();
        state
            .snapshot
            .peers
            .iter()
            .find(|p| p.id == peer)
            .and_then(|p| p.grants_from_peer.as_ref())
            .is_some_and(|g| g.iter().any(|f| f == grant))
    }

    /// Share (or with `None`, stop sharing) one piece of this device's state.
    pub fn channel_set(&self, channel: &str, key: &str, body: Option<Value>) -> Result<()> {
        valid(channel, key, body.as_ref().unwrap_or(&Value::Null))?;
        let mut state = lock(&self.state);
        let id = (channel.to_owned(), key.to_owned());
        if state.local_channels.get(&id) == body.as_ref() {
            return Ok(());
        }
        match &body {
            Some(body) => {
                ensure!(
                    state.local_channels.len() < MAX_STATE_PER_PEER
                        || state.local_channels.contains_key(&id),
                    "Too many shared items"
                );
                state.quiet().local_channels.insert(id, body.clone());
            }
            None => {
                state.quiet().local_channels.remove(&id);
            }
        }
        let op = if body.is_some() { "set" } else { "remove" };
        for (peer, session) in &state.sessions {
            if session.authorized.load(Ordering::SeqCst)
                && Self::grants_to(&state, peer, channel)
                && lists(state.snapshot.peers.iter().find(|p| &p.id == peer), channel)
            {
                let _ = session.tx.try_send(Frame::Control(Control::Channel {
                    channel: channel.into(),
                    key: key.into(),
                    op: op.into(),
                    body: body.clone().unwrap_or_default(),
                }));
            }
        }
        Ok(())
    }

    /// Everything this device shares with one device, on connecting and when
    /// a grant is turned on.
    pub(crate) fn send_channel_state(&self, peer: &str, session: &Session) {
        let state = lock(&self.state);
        let target = state.snapshot.peers.iter().find(|p| p.id == peer);
        for ((channel, key), body) in &state.local_channels {
            if Self::grants_to(&state, peer, channel) && lists(target, channel) {
                let _ = session.tx.try_send(Frame::Control(Control::Channel {
                    channel: channel.clone(),
                    key: key.clone(),
                    op: "set".into(),
                    body: body.clone(),
                }));
            }
        }
    }

    /// A request or reply to one device: either side's grant allows it, and
    /// the receiver checks whose.
    pub fn channel_send(&self, peer: &str, channel: &str, key: &str, body: Value) -> Result<()> {
        valid(channel, key, &body)?;
        let session = self.authorized_session(peer)?;
        {
            let state = lock(&self.state);
            let target = state.snapshot.peers.iter().find(|p| p.id == peer);
            let name = target.map(|p| p.name.clone()).unwrap_or_default();
            ensure!(
                lists(target, channel),
                "{name} can't do this. Update OneConnect there to use it."
            );
            ensure!(
                Self::grants_to(&state, peer, channel) || Self::granted_by(&state, peer, channel),
                "{name} hasn't allowed this"
            );
        }
        session
            .tx
            .try_send(Frame::Control(Control::Channel {
                channel: channel.into(),
                key: key.into(),
                op: "send".into(),
                body,
            }))
            .context("Device is busy or disconnected")?;
        Ok(())
    }

    pub(crate) fn receive_channel(
        &self,
        peer: &str,
        channel: &str,
        key: &str,
        op: &str,
        body: Value,
    ) -> Result<()> {
        // A newer build's channel is ignored, not fatal.
        if grant_of(channel).is_none() {
            return Ok(());
        }
        valid(channel, key, &body)?;
        let mut state = lock(&self.state);
        match op {
            "set" => {
                let id = format!("{peer}/{channel}/{key}");
                if let Some(existing) = state.snapshot.channels.iter_mut().find(|s| s.id == id) {
                    if existing.body != body {
                        existing.body = body;
                        existing.updated_at = now();
                    }
                } else {
                    ensure!(
                        state
                            .snapshot
                            .channels
                            .iter()
                            .filter(|s| s.peer_id == peer)
                            .count()
                            < MAX_STATE_PER_PEER,
                        "Too many shared items"
                    );
                    state.snapshot.channels.push(ChannelState {
                        id,
                        peer_id: peer.into(),
                        channel: channel.into(),
                        key: key.into(),
                        body,
                        updated_at: now(),
                    });
                }
            }
            "remove" => {
                let id = format!("{peer}/{channel}/{key}");
                if state.snapshot.channels.iter().any(|s| s.id == id) {
                    state.snapshot.channels.retain(|s| s.id != id);
                }
            }
            "send" => {
                let granted = Self::grants_to(&state, peer, channel);
                if !granted && !Self::granted_by(&state, peer, channel) {
                    return Ok(());
                }
                if state.channel_inbox.len() < MAX_INBOX {
                    // Not quiet: waiters on state changes (the Android pump) wake for it.
                    state.channel_inbox.push(ChannelMessage {
                        peer_id: peer.into(),
                        channel: channel.into(),
                        key: key.into(),
                        body,
                        granted,
                    });
                    self.channel_ready.notify_one();
                }
            }
            _ => bail!("Invalid channel message"),
        }
        Ok(())
    }

    /// What a device stopped allowing is no longer shown here.
    pub(crate) fn drop_withdrawn_channels(state: &mut State, peer: &str) {
        let allowed = state
            .snapshot
            .peers
            .iter()
            .find(|p| p.id == peer)
            .and_then(|p| p.grants_from_peer.clone())
            .unwrap_or_default();
        let keep = |s: &ChannelState| {
            s.peer_id != peer
                || grant_of(&s.channel).is_some_and(|g| allowed.iter().any(|a| a == g))
        };
        if !state.snapshot.channels.iter().all(keep) {
            state.snapshot.channels.retain(keep);
        }
    }

    pub fn take_channel_messages(&self) -> Vec<ChannelMessage> {
        std::mem::take(&mut lock(&self.state).quiet().channel_inbox)
    }
    /// Notified when another device sends a channel message.
    pub fn channel_signal(&self) -> Arc<tokio::sync::Notify> {
        self.channel_ready.clone()
    }
    /// Whether this device currently allows `peer` what `channel` needs.
    pub fn channel_allowed(&self, peer: &str, channel: &str) -> bool {
        let state = lock(&self.state);
        state
            .sessions
            .get(peer)
            .is_some_and(|s| s.authorized.load(Ordering::SeqCst))
            && Self::grants_to(&state, peer, channel)
    }
    /// Online devices this device shares `channel` with.
    pub fn channel_audience(&self, channel: &str) -> Vec<String> {
        let state = lock(&self.state);
        state
            .snapshot
            .peers
            .iter()
            .filter(|p| {
                p.online && Self::grants_to(&state, &p.id, channel) && lists(Some(p), channel)
            })
            .map(|p| p.id.clone())
            .collect()
    }
}
