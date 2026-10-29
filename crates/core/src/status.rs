// SPDX-License-Identifier: GPL-3.0-only
//! Phone status: signal, network type, free storage and ringer mode, shared
//! by a phone with devices it allows ("See your phone status"). Only sent to
//! devices that list `status`, so older builds never receive it.
#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
use super::*;

pub(crate) fn validate(status: &PhoneStatus) -> Result<()> {
    ensure!(
        status.signal.is_none_or(|s| s <= 4)
            && status
                .network
                .as_deref()
                .is_none_or(|n| ["wifi", "cellular", "ethernet", "none"].contains(&n))
            && status
                .ringer
                .as_deref()
                .is_none_or(|r| ["normal", "vibrate", "silent"].contains(&r))
            && status
                .storage_free
                .zip(status.storage_total)
                .is_none_or(|(free, total)| free <= total),
        "Invalid phone status"
    );
    Ok(())
}

fn understands(peer: Option<&Peer>) -> bool {
    peer.and_then(|p| p.capabilities.as_ref())
        .is_some_and(|c| c.contains_key("status"))
}
/// Older devices reject fields they don't know: Do Not Disturb goes only to
/// devices that list `status.dnd`.
fn shown(peer: Option<&Peer>, status: Option<PhoneStatus>) -> Option<PhoneStatus> {
    let dnd = peer
        .and_then(|p| p.capabilities.as_ref())
        .is_some_and(|c| c.contains_key("status.dnd"));
    status.map(|s| PhoneStatus {
        dnd: s.dnd.filter(|_| dnd),
        ..s
    })
}

impl Engine {
    /// The phone's current status, sent at once to every device allowed to see it.
    pub fn update_local_status(&self, status: Option<PhoneStatus>) -> Result<()> {
        if let Some(status) = &status {
            validate(status)?;
        }
        let mut state = lock(&self.state);
        if state.local_status == status {
            return Ok(());
        }
        state.quiet().local_status = status.clone();
        for (peer, session) in &state.sessions {
            if session.authorized.load(Ordering::SeqCst)
                && state
                    .trusted
                    .get(peer)
                    .is_some_and(|p| p.permissions.share_status)
                && understands(state.snapshot.peers.iter().find(|p| &p.id == peer))
            {
                let peer = state.snapshot.peers.iter().find(|p| &p.id == peer);
                let _ = session.tx.try_send(Frame::Control(Control::PhoneStatus {
                    status: shown(peer, status.clone()),
                }));
            }
        }
        Ok(())
    }

    /// The current reading for one device: on connecting, and when the grant
    /// changes (none once it is turned off).
    pub(crate) fn send_status(&self, peer: &str, session: &Session) {
        let state = lock(&self.state);
        if !understands(state.snapshot.peers.iter().find(|p| p.id == peer)) {
            return;
        }
        let allowed = state
            .trusted
            .get(peer)
            .is_some_and(|p| p.permissions.share_status);
        let status = allowed.then(|| state.local_status.clone()).flatten();
        if allowed && status.is_none() {
            return;
        }
        let status = shown(state.snapshot.peers.iter().find(|p| p.id == peer), status);
        let _ = session
            .tx
            .try_send(Frame::Control(Control::PhoneStatus { status }));
    }

    pub(crate) fn receive_status(&self, peer: &str, status: Option<PhoneStatus>) -> Result<()> {
        if let Some(status) = &status {
            validate(status)?;
        }
        let mut state = lock(&self.state);
        state.snapshot.statuses.retain(|s| s.peer_id != peer);
        if let Some(status) = status {
            state.snapshot.statuses.push(RemoteStatus {
                peer_id: peer.into(),
                status,
                updated_at: now(),
            });
        }
        Ok(())
    }
}
