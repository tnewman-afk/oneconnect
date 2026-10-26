// SPDX-License-Identifier: GPL-3.0-only
use super::*;

pub(crate) fn validate(status: &MediaStatus) -> Result<()> {
    ensure!(
        !status.session_id.is_empty()
            && status.session_id.len() <= 512
            && status.title.len() <= 1024
            && status.artist.len() <= 1024,
        "Invalid media metadata"
    );
    ensure!(
        status.duration_ms <= 31_536_000_000 && status.position_ms <= 31_536_000_000,
        "Invalid media duration"
    );
    ensure!(
        status.actions.len() <= 5
            && status
                .actions
                .iter()
                .all(|a| ["play", "pause", "next", "previous", "seek"].contains(&a.as_str())),
        "Invalid media controls"
    );
    Ok(())
}

impl Engine {
    pub fn update_local_media(&self, status: Option<MediaStatus>) -> Result<()> {
        if let Some(status) = &status {
            validate(status)?;
        }
        let mut state = lock(&self.state);
        // Local readings are sent to peers, not shown here.
        state.quiet().local_media = status.clone();
        for (peer, session) in &state.sessions {
            if session.authorized.load(Ordering::SeqCst)
                && state
                    .trusted
                    .get(peer)
                    .is_some_and(|p| p.permissions.share_media)
            {
                let _ = session.tx.try_send(Frame::Control(Control::Media {
                    status: status.clone(),
                }));
            }
        }
        Ok(())
    }

    pub fn send_media_command(
        &self,
        peer: &str,
        session_id: &str,
        action: &str,
        position_ms: u64,
    ) -> Result<()> {
        let session = self.authorized_session(peer)?;
        let state = lock(&self.state);
        let remote = state
            .snapshot
            .media
            .iter()
            .find(|m| {
                m.peer_id == peer
                    && m.status.session_id == session_id
                    && now().saturating_sub(m.updated_at) <= 10
            })
            .context("Media session ended. Refresh and try again.")?;
        ensure!(
            remote.status.actions.iter().any(|a| a == action),
            "This player does not support that control"
        );
        ensure!(
            position_ms <= remote.status.duration_ms,
            "Seek is outside this video or track"
        );
        session.tx.try_send(Frame::Control(Control::MediaCommand {
            session_id: session_id.into(),
            action: action.into(),
            position_ms,
        }))?;
        Ok(())
    }

    // The provider rechecks consent and the current player immediately before OS dispatch.
    pub fn media_command_allowed(&self, command: &MediaCommand) -> bool {
        let state = lock(&self.state);
        state
            .trusted
            .get(&command.peer_id)
            .is_some_and(|p| p.permissions.share_media)
            && state
                .sessions
                .get(&command.peer_id)
                .is_some_and(|s| s.authorized.load(Ordering::SeqCst))
            && state.local_media.as_ref().is_some_and(|s| {
                s.session_id == command.session_id
                    && s.actions.contains(&command.action)
                    && command.position_ms <= s.duration_ms
            })
    }

    pub fn take_media_commands(&self) -> Vec<MediaCommand> {
        std::mem::take(&mut lock(&self.state).quiet().media_commands)
    }
    /// Whether any connected device may see this computer's media now.
    pub fn shares_media(&self) -> bool {
        let state = lock(&self.state);
        state.snapshot.peers.iter().any(|p| {
            p.paired
                && p.online
                && state
                    .trusted
                    .get(&p.id)
                    .is_some_and(|t| t.permissions.share_media)
        })
    }
    /// Notified when a remote device queues a playback command.
    pub fn media_command_signal(&self) -> Arc<tokio::sync::Notify> {
        self.media_commands_ready.clone()
    }

    pub fn finish_media_command(&self, command: &MediaCommand, error: Option<String>) {
        if let Ok(session) = self.authorized_session(&command.peer_id) {
            let _ = session.tx.try_send(Frame::Control(Control::MediaResult {
                error: error.map(|v| v.chars().take(200).collect()),
            }));
        }
    }
}
