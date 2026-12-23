// SPDX-License-Identifier: GPL-3.0-only
//! Ask before receiving (plan §6.3) and Send later for text and links.
//! An offer from a device set to "Ask each time" waits for the person; the
//! sender is told so and waits longer. Text for an offline device is kept,
//! sealed like Activity, and goes out when the device connects.
use super::*;
use serde::{Deserialize, Serialize};

/// How long an offer waits for an answer; the sender waits a little longer.
pub(crate) const OFFER_DECISION: Duration = Duration::from_secs(110);
pub(crate) const OFFER_WAIT: Duration = Duration::from_secs(120);
const OFFER_LIMIT: usize = 16;
pub(crate) const OFFER_DECLINED: &str = "The receiving device declined this file";
pub(crate) const OFFER_UNANSWERED: &str = "The receiving device didn’t answer";
/// Queued text expires after a week, as the plan's Send later does.
const OUTBOX_LIFETIME: u64 = 7 * 86_400;
const OUTBOX_LIMIT: usize = 100;
const OUTBOX_FILE: &str = "outbox.bin";

#[derive(Clone)]
pub(crate) struct PendingOffer {
    pub peer: String,
    pub name: String,
    pub size: u64,
    pub sha256: String,
    pub at: Instant,
    /// Set for a folder: how many files it holds.
    pub files: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Queued {
    pub id: String,
    pub peer: String,
    pub text: String,
    pub kind: String,
    pub queued_at: u64,
}

impl Engine {
    /// A verified offer to ask the person about. Returns false when too many
    /// are already waiting, so the caller declines it.
    pub(crate) fn hold_offer(
        state: &mut State,
        peer: &str,
        id: &str,
        name: &str,
        size: u64,
        sha256: &str,
        files: Option<u32>,
    ) -> bool {
        if state.pending_offers.len() >= OFFER_LIMIT
            || state.pending_offers.contains_key(id)
            || state.accepted_offers.contains_key(id)
            || state.snapshot.transfers.iter().any(|t| {
                t.id == id
                    && !(t.peer_id == peer && t.direction == "receive" && t.status == "failed")
            })
        {
            return false;
        }
        state.pending_offers.insert(
            id.into(),
            PendingOffer {
                peer: peer.into(),
                name: name.into(),
                size,
                sha256: sha256.into(),
                at: Instant::now(),
                files,
            },
        );
        state.snapshot.file_offers.push(FileOffer {
            id: id.into(),
            peer_id: peer.into(),
            file_name: name.into(),
            size,
            offered_at: now(),
            files,
            guest_name: None,
        });
        true
    }
    /// The person's answer. Accepting still requires the files grant.
    pub fn answer_file_offer(&self, id: &str, accept: bool) -> Result<()> {
        let mut state = lock(&self.state);
        Self::expire_offers(&mut state);
        let offer = state
            .pending_offers
            .get(id)
            .cloned()
            .context("This file offer has ended")?;
        let session = state
            .sessions
            .get(&offer.peer)
            .cloned()
            .context("Device disconnected")?;
        let allowed = Self::current_guest(&state, &offer.peer, &session)
            || (session.authorized.load(Ordering::SeqCst)
                && state
                    .trusted
                    .get(&offer.peer)
                    .is_some_and(|p| p.permissions.receive_files));
        // Keep the question actionable if the outgoing queue is full.
        let permit = session
            .tx
            .try_reserve()
            .context("Device is busy or disconnected")?;
        let frame = if accept && allowed {
            if let Some(files) = offer.files {
                self.accept_folder(&mut state, &offer.peer, id, &offer.name, files, offer.size)?
            } else {
                state.snapshot.transfers.retain(|t| {
                    !(t.id == id
                        && t.peer_id == offer.peer
                        && t.direction == "receive"
                        && t.status == "failed")
                });
                Self::add_transfer_locked(
                    &mut state,
                    Transfer {
                        id: id.into(),
                        peer_id: offer.peer.clone(),
                        file_name: offer.name.clone(),
                        total_bytes: offer.size,
                        transferred_bytes: 0,
                        direction: "receive".into(),
                        status: "receiving".into(),
                        error: None,
                        started_at: now(),
                        folder: None,
                    },
                )?;
                state.accepted_offers.insert(id.into(), offer);
                Control::FileAccept { id: id.into() }
            }
        } else {
            Control::FileResult {
                id: id.into(),
                ok: false,
                error: Some(
                    if allowed {
                        OFFER_DECLINED
                    } else {
                        FILE_PERMISSION_DENIED
                    }
                    .into(),
                ),
            }
        };
        state.pending_offers.remove(id);
        state.snapshot.file_offers.retain(|o| o.id != id);
        permit.send(Frame::Control(frame));
        ensure!(!accept || allowed, "This file offer has ended");
        Ok(())
    }
    /// A different session must obtain its own acceptance.
    pub(crate) fn clear_offers(state: &mut State, peer: &str) {
        state.pending_offers.retain(|_, o| o.peer != peer);
        state.accepted_offers.retain(|_, o| o.peer != peer);
        state.snapshot.file_offers.retain(|o| o.peer_id != peer);
    }
    /// The first data frame starts a manually accepted file. For an empty
    /// file FileEnd itself is the first frame.
    pub(crate) fn begin_accepted(
        &self,
        peer: &str,
        session: &Arc<Session>,
        id: &str,
        incoming: &mut resume::IncomingFiles,
    ) -> Result<()> {
        if incoming.contains_key(id) {
            return Ok(());
        }
        let mut state = lock(&self.state);
        ensure!(
            state
                .sessions
                .get(peer)
                .is_some_and(|s| Arc::ptr_eq(s, session)),
            "Device disconnected"
        );
        if !state
            .accepted_offers
            .get(id)
            .is_some_and(|o| o.peer == peer)
        {
            return Ok(());
        }
        ensure!(incoming.len() < 4, "Too many incoming files");
        let offer = state
            .accepted_offers
            .remove(id)
            .context("File offer ended")?;
        drop(state);
        let partial =
            resume::partial_path(&self.config.receive_dir, peer, &offer.sha256, offer.size);
        let resumable =
            self.peer_lists(peer, "files.resume") && !incoming.values().any(|f| f.temp == partial);
        let file = self.open_incoming(
            resumable.then_some(peer),
            false,
            &offer.name,
            offer.size,
            &offer.sha256,
        )?;
        incoming.insert(id.into(), file);
        Ok(())
    }
    /// Offers nobody answered are declined; runs with housekeeping.
    pub(crate) fn expire_offers(state: &mut State) {
        let expired: Vec<String> = state
            .pending_offers
            .iter()
            .filter(|(_, offer)| offer.at.elapsed() >= OFFER_DECISION)
            .map(|(id, _)| id.clone())
            .collect();
        for id in expired {
            let Some(offer) = state.pending_offers.remove(&id) else {
                continue;
            };
            state.snapshot.file_offers.retain(|o| o.id != id);
            if let Some(session) = state.sessions.get(&offer.peer) {
                let _ = session.tx.try_send(Frame::Control(Control::FileResult {
                    id,
                    ok: false,
                    error: Some(OFFER_UNANSWERED.into()),
                }));
            }
        }
        state
            .accepted_offers
            .retain(|_, offer| offer.at.elapsed() < OFFER_WAIT * 2);
    }
    /// Removes any offer or acceptance for this transfer, after a Cancel.
    pub(crate) fn forget_offer(state: &mut State, peer: &str, id: &str) {
        if state.pending_offers.get(id).is_some_and(|o| o.peer == peer) {
            state.pending_offers.remove(id);
            state.snapshot.file_offers.retain(|o| o.id != id);
        }
        if state
            .accepted_offers
            .get(id)
            .is_some_and(|o| o.peer == peer)
        {
            state.accepted_offers.remove(id);
        }
    }
    /// Keep text for an offline device. It shows as queued in Activity.
    pub(crate) fn queue_text(&self, peer: &str, id: &str, text: &str, kind: &str) -> Result<()> {
        let mut state = lock(&self.state);
        ensure!(
            state.trusted.get(peer).is_some_and(|p| p.paired),
            "Device is not connected"
        );
        ensure!(
            state.outbox.len() < OUTBOX_LIMIT,
            "Too many items are waiting to send. Connect your devices first."
        );
        let item = Queued {
            id: id.into(),
            peer: peer.into(),
            text: text.into(),
            kind: kind.into(),
            queued_at: now(),
        };
        state.outbox.push(item);
        Self::record_message(
            &mut state,
            Message {
                id: id.into(),
                peer_id: peer.into(),
                text: text.into(),
                kind: kind.into(),
                received_at: now(),
                direction: "send".into(),
                delivery: Some("queued".into()),
            },
        );
        self.save_outbox(&state.outbox);
        Ok(())
    }
    /// Send what was queued for this device, now that it is connected.
    pub(crate) fn flush_outbox(&self, peer: &str, session: &Session) {
        let mut state = lock(&self.state);
        if !state.outbox.iter().any(|item| item.peer == peer) {
            return;
        }
        Self::expire_outbox(&mut state);
        let mut sent = vec![];
        for item in state.outbox.iter().filter(|item| item.peer == peer) {
            let control = Control::Text {
                id: item.id.clone(),
                text: item.text.clone(),
                kind: item.kind.clone(),
            };
            if session.tx.try_send(Frame::Control(control)).is_err() {
                break;
            }
            sent.push(item.id.clone());
        }
        state.outbox.retain(|item| !sent.contains(&item.id));
        for message in state
            .snapshot
            .messages
            .iter_mut()
            .filter(|m| sent.contains(&m.id))
        {
            message.delivery = Some("sent".into());
        }
        self.save_outbox(&state.outbox);
    }
    fn expire_outbox(state: &mut State) {
        let oldest = now().saturating_sub(OUTBOX_LIFETIME);
        let expired: Vec<String> = state
            .outbox
            .iter()
            .filter(|item| item.queued_at < oldest)
            .map(|item| item.id.clone())
            .collect();
        state.outbox.retain(|item| !expired.contains(&item.id));
        for message in state
            .snapshot
            .messages
            .iter_mut()
            .filter(|m| expired.contains(&m.id))
        {
            message.delivery = Some("expired".into());
        }
    }
    /// Queued text, restored at start. Missing Activity entries come back too.
    pub(crate) fn load_outbox(&self, state: &mut State) {
        let Ok(data) = std::fs::read(self.config.storage_dir.join(OUTBOX_FILE)) else {
            return;
        };
        let Ok(items) = history::open(&self.identity.key, &data)
            .and_then(|plain| Ok(serde_json::from_slice::<Vec<Queued>>(&plain)?))
        else {
            return;
        };
        for item in items {
            if !state.trusted.contains_key(&item.peer) {
                continue;
            }
            if !state.snapshot.messages.iter().any(|m| m.id == item.id) {
                Self::record_message(
                    state,
                    Message {
                        id: item.id.clone(),
                        peer_id: item.peer.clone(),
                        text: item.text.clone(),
                        kind: item.kind.clone(),
                        received_at: item.queued_at,
                        direction: "send".into(),
                        delivery: Some("queued".into()),
                    },
                );
            }
            state.outbox.push(item);
        }
        Self::expire_outbox(state);
    }
    pub(crate) fn save_outbox(&self, outbox: &[Queued]) {
        let path = self.config.storage_dir.join(OUTBOX_FILE);
        if outbox.is_empty() {
            let _ = std::fs::remove_file(path);
            return;
        }
        if let Ok(sealed) = serde_json::to_vec(outbox)
            .map_err(anyhow::Error::from)
            .and_then(|plain| history::seal(&self.identity.key, &plain))
        {
            let _ = security::atomic_write(&path, &sealed);
        }
    }
}
