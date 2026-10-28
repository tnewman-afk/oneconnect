// SPDX-License-Identifier: GPL-3.0-only
//! Ring, Lock and Keep awake: one device asks, the other acts only while it
//! allows that device to. Rings and keep-awakes are shown on both sides and
//! end when either side stops them, the grant is turned off or the device
//! leaves. The platform (daemon or Android service) does the ringing, locking
//! and inhibiting; it rechecks consent through this engine first.
#[cfg(test)]
#[path = "actions_tests.rs"]
mod tests;
use super::*;

/// Actions another device can ask for. Each is also a grant and a capability.
pub const ACTIONS: [&str; 3] = ["ring", "lock", "awake"];
/// Lock is a single request; the others last until stopped.
fn lasting(kind: &str) -> bool {
    kind != "lock"
}
pub(crate) fn allows(permissions: &PeerPermissions, kind: &str) -> bool {
    match kind {
        "ring" => permissions.ring_device,
        "lock" => permissions.lock_device,
        "awake" => permissions.keep_awake,
        _ => false,
    }
}
fn action_id(incoming: bool, peer: &str, kind: &str) -> String {
    format!("{}:{peer}:{kind}", if incoming { "in" } else { "out" })
}

impl Engine {
    /// Ask a device to ring, lock or stay awake (`active`), or to stop.
    pub fn request_action(&self, peer: &str, kind: &str, active: bool) -> Result<()> {
        ensure!(ACTIONS.contains(&kind), "Unknown action");
        ensure!(active || lasting(kind), "Lock can't be undone remotely");
        let session = self.authorized_session(peer)?;
        {
            let state = lock(&self.state);
            let remote = state
                .snapshot
                .peers
                .iter()
                .find(|p| p.id == peer)
                .context("Device is offline")?;
            ensure!(
                remote
                    .capabilities
                    .as_ref()
                    .is_some_and(|c| c.contains_key(kind)),
                "{} can't do this. Update OneConnect there to use it.",
                remote.name
            );
            ensure!(
                !active
                    || remote
                        .grants_from_peer
                        .as_ref()
                        .is_some_and(|g| g.iter().any(|f| f == kind)),
                "{} doesn't allow this yet",
                remote.name
            );
        }
        session
            .tx
            .try_send(Frame::Control(Control::Action {
                kind: kind.into(),
                active,
            }))
            .context("Device is busy or disconnected")?;
        if lasting(kind) {
            let mut state = lock(&self.state);
            let id = action_id(false, peer, kind);
            state.snapshot.actions.retain(|a| a.id != id);
            if active {
                state.snapshot.actions.push(DeviceAction {
                    id,
                    peer_id: peer.into(),
                    kind: kind.into(),
                    incoming: false,
                    since: now(),
                    error: None,
                });
            }
        }
        Ok(())
    }

    pub(crate) fn receive_action(
        &self,
        peer: &str,
        session: &Session,
        kind: &str,
        active: bool,
    ) -> Result<()> {
        if !ACTIONS.contains(&kind) {
            // A newer build's action: say no, without ending the session.
            return self.send_action_state(session, kind, false, Some("Not supported here"));
        }
        let mut state = lock(&self.state);
        ensure!(
            state.sessions.get(peer).is_some_and(|s| s.id == session.id),
            "Stale device session"
        );
        let allowed = state
            .trusted
            .get(peer)
            .is_some_and(|p| allows(&p.permissions, kind));
        if active && !allowed {
            drop(state);
            return self.send_action_state(session, kind, false, Some("Not allowed"));
        }
        if !lasting(kind) {
            if state.lock_requests.len() < 8 && !state.lock_requests.iter().any(|p| p == peer) {
                state.quiet().lock_requests.push(peer.into());
            }
            drop(state);
            self.actions_ready.notify_one();
            return Ok(());
        }
        let id = action_id(true, peer, kind);
        let present = state.snapshot.actions.iter().any(|a| a.id == id);
        if active && !present {
            state.snapshot.actions.push(DeviceAction {
                id,
                peer_id: peer.into(),
                kind: kind.into(),
                incoming: true,
                since: now(),
                error: None,
            });
        } else if !active && present {
            state.snapshot.actions.retain(|a| a.id != id);
        }
        drop(state);
        self.actions_ready.notify_one();
        self.send_action_state(session, kind, active, None)
    }

    pub(crate) fn receive_action_state(
        &self,
        peer: &str,
        kind: &str,
        active: bool,
        error: Option<String>,
    ) -> Result<()> {
        ensure!(
            kind.len() <= 40 && error.as_ref().is_none_or(|e| e.len() <= 200),
            "Invalid action state"
        );
        if !ACTIONS.contains(&kind) {
            return Ok(());
        }
        let mut state = lock(&self.state);
        let id = action_id(false, peer, kind);
        state.snapshot.actions.retain(|a| a.id != id);
        // A refusal stays visible until the next request; a stop simply ends it.
        if active || error.is_some() {
            state.snapshot.actions.push(DeviceAction {
                id,
                peer_id: peer.into(),
                kind: kind.into(),
                incoming: false,
                since: now(),
                error,
            });
        }
        Ok(())
    }

    fn send_action_state(
        &self,
        session: &Session,
        kind: &str,
        active: bool,
        error: Option<&str>,
    ) -> Result<()> {
        let _ = session.tx.try_send(Frame::Control(Control::ActionState {
            kind: kind.into(),
            active,
            error: error.map(Into::into),
        }));
        Ok(())
    }

    /// Stop ringing or keeping awake for a device, from this side.
    pub fn stop_action(&self, peer: &str, kind: &str) {
        let id = action_id(true, peer, kind);
        let session = {
            let mut state = lock(&self.state);
            if !state.snapshot.actions.iter().any(|a| a.id == id) {
                return;
            }
            state.snapshot.actions.retain(|a| a.id != id);
            state.sessions.get(peer).cloned()
        };
        self.actions_ready.notify_one();
        if let Some(session) = session {
            let _ = self.send_action_state(&session, kind, false, None);
        }
    }

    /// End what a device is doing here when its grant is turned off.
    pub(crate) fn end_actions(&self, peer: &str, kind: &str) {
        if lasting(kind) {
            self.stop_action(peer, kind);
        } else {
            lock(&self.state)
                .quiet()
                .lock_requests
                .retain(|p| p != peer);
        }
    }

    /// Devices that asked to lock this computer. The platform locks once,
    /// after checking `action_allowed`, then reports with `finish_lock`.
    pub fn take_lock_requests(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.state).quiet().lock_requests)
    }

    pub fn finish_lock(&self, peer: &str, error: Option<String>) {
        if let Ok(session) = self.authorized_session(peer) {
            let _ = self.send_action_state(&session, "lock", false, error.as_deref());
        }
    }

    /// Checked again just before the platform acts.
    pub fn action_allowed(&self, peer: &str, kind: &str) -> bool {
        let state = lock(&self.state);
        state
            .trusted
            .get(peer)
            .is_some_and(|p| allows(&p.permissions, kind))
            && state
                .sessions
                .get(peer)
                .is_some_and(|s| s.authorized.load(Ordering::SeqCst))
    }

    /// Wakes the platform when an action starts, stops or a lock is asked for.
    pub fn action_signal(&self) -> Arc<tokio::sync::Notify> {
        self.actions_ready.clone()
    }
}
