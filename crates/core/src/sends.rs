// SPDX-License-Identifier: GPL-3.0-only
//! Sends that outlast the sender (plan §14, Phase 4, 4.2). A file or folder
//! sent to a device that can resume is recorded, sealed like the text outbox,
//! until it ends. After a restart its row waits for the device again and the
//! send continues from what the receiver kept. Records expire after a week.
use super::*;
use serde::{Deserialize, Serialize};

const SENDS_FILE: &str = "sends.bin";
const SEND_LIFETIME: u64 = 7 * 86_400;
const SENDS_LIMIT: usize = 64;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PendingSend {
    pub id: String,
    pub peer: String,
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub folder: bool,
    pub queued_at: u64,
}

impl Engine {
    /// Runs one send until it ends. Without a session it first waits for the
    /// device; a device that can resume gets it again after a disconnect.
    /// The durable record, if any, goes when the send ends.
    pub(crate) async fn drive_send<F, Fut>(
        self: Arc<Self>,
        peer: String,
        id: String,
        session: Option<Arc<Session>>,
        attempt: F,
    ) where
        F: Fn(Arc<Self>, Arc<Session>) -> Fut,
        Fut: std::future::Future<Output = Result<()>>,
    {
        let mut session = match session {
            Some(session) => session,
            None => match self.wait_for_device(&peer, &id).await {
                Some(session) => session,
                None => return self.end_send(&id, None, "Device disconnected").await,
            },
        };
        loop {
            let resumable = self.peer_lists(&peer, "files.resume");
            let Err(err) = attempt(self.clone(), session.clone()).await else {
                return self.forget_send(&id);
            };
            let gone = session.tx.is_closed()
                || !self
                    .authorized_session(&peer)
                    .is_ok_and(|s| Arc::ptr_eq(&s, &session));
            if resumable && gone {
                if self.await_resume(&peer, &id, &session).await {
                    if let Ok(next) = self.authorized_session(&peer) {
                        session = next;
                        continue;
                    }
                }
                return self
                    .end_send(&id, Some(&session), "Device disconnected")
                    .await;
            }
            return self.end_send(&id, Some(&session), &err.to_string()).await;
        }
    }
    /// Waits for room to tell the device, as a full queue must not lose the Cancel.
    async fn end_send(&self, id: &str, session: Option<&Arc<Session>>, error: &str) {
        // Shutdown aborts the worker. A durable send still belongs to the next run.
        if self.stopped.load(Ordering::SeqCst) {
            return;
        }
        if self.transfer_status(id) != "failed" {
            self.update_transfer(id, "failed", None, Some(error.into()));
        }
        if let Some(session) = session {
            let _ = session
                .tx
                .send(Frame::Control(Control::Cancel { id: id.into() }))
                .await;
        }
        self.forget_send(id);
    }
    /// A restored send waits, cancellable, until its device is back or the
    /// record expires.
    async fn wait_for_device(&self, peer: &str, id: &str) -> Option<Arc<Session>> {
        let expires = lock(&self.state)
            .sends
            .iter()
            .find(|s| s.id == id)
            .map_or(0, |s| s.queued_at + SEND_LIFETIME);
        while now() < expires && !self.stopped.load(Ordering::SeqCst) {
            if self.transfer_status(id) == "cancelled"
                || !lock(&self.state).trusted.contains_key(peer)
            {
                return None;
            }
            // Its features arrive just after the link: without them this send would
            // be taken for one that can't resume, and fail if the link is replaced.
            if self.features_known(peer) {
                if let Ok(session) = self.authorized_session(peer) {
                    return Some(session);
                }
            }
            tokio::time::sleep(Duration::from_millis(500)).await;
        }
        None
    }
    pub(crate) fn features_known(&self, peer: &str) -> bool {
        lock(&self.state)
            .snapshot
            .peers
            .iter()
            .any(|p| p.id == peer && p.capabilities.is_some())
    }
    /// Keeps a send to a device that can resume until it ends.
    pub(crate) fn remember_send(&self, send: PendingSend) {
        if !self.peer_lists(&send.peer, "files.resume") {
            return;
        }
        let mut state = lock(&self.state);
        if state.sends.len() >= SENDS_LIMIT || !state.trusted.contains_key(&send.peer) {
            return;
        }
        state.sends.push(send);
        // Serialize writes with mutations so an older worker cannot restore a
        // cancelled item or remove a newer send.
        self.save_sends(&state.sends);
    }
    /// Private host API for reclaiming staged Android sources after process death.
    pub fn pending_send_sources(&self) -> BTreeMap<String, PathBuf> {
        lock(&self.state)
            .sends
            .iter()
            .map(|s| (s.id.clone(), s.path.clone()))
            .collect()
    }
    pub(crate) fn forget_send(&self, id: &str) {
        let mut state = lock(&self.state);
        self.forget_send_locked(&mut state, id);
    }
    pub(crate) fn forget_send_locked(&self, state: &mut State, id: &str) {
        if !state.sends.iter().any(|s| s.id == id) {
            return;
        }
        state.sends.retain(|s| s.id != id);
        self.save_sends(&state.sends);
    }
    /// Forgetting a device drops the sends waiting for it.
    pub(crate) fn forget_sends_to(&self, state: &mut State, peer: &str) {
        state.sends.retain(|s| s.peer != peer);
        for transfer in &mut state.snapshot.transfers {
            if transfer.peer_id == peer
                && transfer.direction == "send"
                && !matches!(
                    transfer.status.as_str(),
                    "complete" | "failed" | "cancelled"
                )
            {
                transfer.status = "cancelled".into();
            }
        }
        self.save_sends(&state.sends);
    }
    fn save_sends(&self, sends: &[PendingSend]) {
        let path = self.config.storage_dir.join(SENDS_FILE);
        if sends.is_empty() {
            let _ = std::fs::remove_file(path);
            return;
        }
        if let Ok(sealed) = serde_json::to_vec(sends)
            .map_err(anyhow::Error::from)
            .and_then(|plain| history::seal(&self.identity.key, &plain))
        {
            let _ = security::atomic_write(&path, &sealed);
        }
    }
    /// At start: each unfinished send to a still-trusted device shows as
    /// waiting for it, and starts again once it connects.
    pub(crate) fn resume_sends(self: &Arc<Self>) {
        let Ok(data) = std::fs::read(self.config.storage_dir.join(SENDS_FILE)) else {
            return;
        };
        let Ok(items) = history::open(&self.identity.key, &data)
            .and_then(|plain| Ok(serde_json::from_slice::<Vec<PendingSend>>(&plain)?))
        else {
            return;
        };
        let oldest = now().saturating_sub(SEND_LIFETIME);
        let items: Vec<PendingSend> = {
            let mut state = lock(&self.state);
            let items: Vec<PendingSend> = items
                .into_iter()
                .filter(|s| s.queued_at >= oldest && state.trusted.contains_key(&s.peer))
                .filter(|s| uuid::Uuid::parse_str(&s.id).is_ok() && s.path.exists())
                .take(SENDS_LIMIT)
                .collect();
            for send in &items {
                state
                    .snapshot
                    .transfers
                    .retain(|t| t.id != send.id && t.folder.as_deref() != Some(&send.id));
                let _ = Self::add_transfer_locked(
                    &mut state,
                    Transfer {
                        id: send.id.clone(),
                        peer_id: send.peer.clone(),
                        file_name: send.name.clone(),
                        total_bytes: send.size,
                        transferred_bytes: 0,
                        direction: "send".into(),
                        status: "queued".into(),
                        error: None,
                        started_at: send.queued_at,
                        folder: send.folder.then(|| send.id.clone()),
                    },
                );
            }
            state.sends.clone_from(&items);
            self.save_sends(&state.sends);
            items
        };
        for send in items {
            if send.folder {
                self.spawn_folder_send(send, None);
            } else {
                self.spawn_file_send(send, None, false);
            }
        }
    }
    pub(crate) fn spawn_file_send(
        self: &Arc<Self>,
        send: PendingSend,
        session: Option<Arc<Session>>,
        library: bool,
    ) {
        let id = uuid::Uuid::parse_str(&send.id).expect("send ids are UUIDs");
        let (peer, send_id) = (send.peer.clone(), send.id.clone());
        let send = Arc::new(send);
        let task = self.runtime.spawn(self.clone().drive_send(
            peer,
            send_id,
            session,
            move |engine, session| {
                let send = send.clone();
                async move {
                    engine
                        .send_file_async(
                            &send.peer,
                            session,
                            id,
                            &send.path,
                            (&send.name, send.size),
                            if library {
                                Origin::Library
                            } else {
                                Origin::Picked
                            },
                        )
                        .await
                }
            },
        ));
        self.track_task(task.abort_handle());
    }
    pub(crate) fn spawn_folder_send(
        self: &Arc<Self>,
        send: PendingSend,
        session: Option<Arc<Session>>,
    ) {
        let (peer, send_id) = (send.peer.clone(), send.id.clone());
        let send = Arc::new(send);
        let task = self.runtime.spawn(self.clone().drive_send(
            peer,
            send_id,
            session,
            move |engine, session| {
                let send = send.clone();
                async move {
                    // A restored folder is read again: what it holds now is sent.
                    let (entries, size) = folders::walk(&send.path)?;
                    engine
                        .send_folder_async(
                            &send.peer, &session, &send.id, &send.name, &entries, size,
                        )
                        .await
                }
            },
        ));
        self.track_task(task.abort_handle());
    }
}
