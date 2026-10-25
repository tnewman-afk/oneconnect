// SPDX-License-Identifier: GPL-3.0-only
//! OneConnect's local device engine. Unknown TLS identities can only pair.
#[cfg(test)]
mod battery_tests;
#[cfg(test)]
mod connect_tests;
mod invitation;
mod library;
mod media;
mod models;
pub use invitation::PairingInvitation;
#[cfg(test)]
mod permissions_tests;
mod protocol;
mod publication;
pub mod security;
#[cfg(test)]
mod security_tests;
pub use models::*;
pub use protocol::validate_file_name;
pub use security::{create_identity, IdentityMaterial};

use anyhow::{bail, ensure, Context, Result};
use protocol::{Control, Frame};
use security::{fingerprint, Identity};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    runtime::Runtime,
    sync::{mpsc, oneshot, Semaphore},
    task::{AbortHandle, JoinHandle},
};
use tokio_rustls::{TlsAcceptor, TlsConnector, TlsStream};

const SERVICE_TYPE: &str = "_oneconnect._tcp.local.";
const HISTORY_LIMIT: usize = 200;
const FILE_PERMISSION_DENIED: &str = "File sharing is blocked on the receiving device";
const BATTERY_HEARTBEAT: Duration = Duration::from_secs(30);
const BATTERY_UPDATE_INTERVAL: Duration = Duration::from_secs(2);
const BATTERY_FRESHNESS: Duration = Duration::from_secs(120);
const LOCAL_BATTERY_FRESHNESS: Duration = Duration::from_secs(90);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const PAIRING_TIMEOUT: Duration = Duration::from_secs(120);
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}
fn valid_label(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 80 && !s.chars().any(char::is_control)
}

// The final Engine reference may be released by one of its own async tasks.
// Runtime shutdown must never block that worker thread.
struct EngineRuntime(Option<Runtime>);
impl std::ops::Deref for EngineRuntime {
    type Target = Runtime;
    fn deref(&self) -> &Runtime {
        self.0.as_ref().expect("live engine runtime")
    }
}
impl Drop for EngineRuntime {
    fn drop(&mut self) {
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

struct Session {
    id: String,
    // Runtime-only consent deadline. Wall-clock changes cannot extend it.
    pairing_deadline: Instant,
    tx: mpsc::Sender<Frame>,
    authorized: AtomicBool,
    local_approved: AtomicBool,
    remote_approved: AtomicBool,
    abort: Mutex<Vec<AbortHandle>>,
    incoming_changed: tokio::sync::Notify,
    // Notify coalesces provider events without retaining battery values in the
    // transfer queue. The writer reads the current persisted grant at dispatch.
    battery_changed: tokio::sync::Notify,
}
/// Before receipt delivery the caller owns this task. Dropping the caller or
/// timing out aborts only that task; a successful receipt hands it to Engine.
struct PendingConnection(Option<JoinHandle<Result<()>>>);
impl PendingConnection {
    async fn cancel(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
            let _ = task.await;
        }
    }
    fn detach(&mut self) {
        self.0.take();
    }
}
impl Drop for PendingConnection {
    fn drop(&mut self) {
        if let Some(task) = self.0.take() {
            task.abort();
        }
    }
}
/// Session cleanup also runs when its parent task is cancelled before receipt
/// delivery. Matching the TLS exporter ID cannot remove a replacement session.
struct SessionCleanup {
    engine: Arc<Engine>,
    session: Arc<Session>,
}
impl Drop for SessionCleanup {
    fn drop(&mut self) {
        for handle in lock(&self.session.abort).drain(..) {
            handle.abort();
        }
        self.engine.disconnect_session(&self.session.id);
    }
}
#[derive(Default)]
struct BatteryDispatch {
    previous: Option<Option<BatteryStatus>>,
    sent_at: Option<Instant>,
}
impl BatteryDispatch {
    /// Called only at writer dispatch, under the state lock. No battery value
    /// enters a queue, so a pending provider event cannot outlive revocation.
    fn prepare(
        &mut self,
        state: &mut State,
        peer: &str,
        session: &Session,
        instant: Instant,
    ) -> (Option<Frame>, Duration) {
        Engine::expire_batteries(state, instant);
        let freshness_wait = state
            .local_battery_received
            .map(|received| {
                LOCAL_BATTERY_FRESHNESS.saturating_sub(instant.saturating_duration_since(received))
            })
            .unwrap_or(BATTERY_HEARTBEAT);
        let next_heartbeat = BATTERY_HEARTBEAT.min(freshness_wait);
        let authorized = session.authorized.load(Ordering::SeqCst)
            && state.sessions.get(peer).is_some_and(|s| s.id == session.id)
            && state.trusted.get(peer).is_some_and(|p| p.paired)
            && state
                .snapshot
                .peers
                .iter()
                .any(|p| p.id == peer && p.online && p.paired);
        if !authorized {
            return (None, next_heartbeat);
        }
        let allowed = state
            .trusted
            .get(peer)
            .is_some_and(|p| p.permissions.share_battery);
        let status = if allowed {
            state.snapshot.local_battery
        } else {
            None
        };
        if !allowed && !matches!(self.previous, Some(Some(_))) {
            return (None, next_heartbeat);
        }
        let elapsed = self
            .sent_at
            .map(|sent| instant.saturating_duration_since(sent));
        let changed = self.previous != Some(status);
        if !changed {
            if status.is_none() {
                return (None, next_heartbeat);
            }
            if let Some(elapsed) = elapsed.filter(|v| *v < BATTERY_HEARTBEAT) {
                return (None, (BATTERY_HEARTBEAT - elapsed).min(freshness_wait));
            }
        } else if status.is_some() && self.previous.is_some() {
            if let Some(elapsed) = elapsed.filter(|v| *v < BATTERY_UPDATE_INTERVAL) {
                return (
                    None,
                    (BATTERY_UPDATE_INTERVAL - elapsed).min(freshness_wait),
                );
            }
        }
        // This commits a frame to the writer before releasing the state lock.
        // That one in-flight frame can reach the recipient after revocation;
        // the next dispatch withdraws it. Pending events carry no old values.
        self.previous = Some(status);
        self.sent_at = Some(instant);
        (
            Some(Frame::Control(Control::Battery { status })),
            next_heartbeat,
        )
    }
}
struct State {
    invitation: Option<invitation::InvitationRecord>,
    snapshot: Snapshot,
    trusted: BTreeMap<String, Peer>,
    sessions: HashMap<String, Arc<Session>>,
    battery_received: HashMap<String, Instant>,
    local_battery_received: Option<Instant>,
    local_media: Option<MediaStatus>,
    media_commands: Vec<MediaCommand>,
}
pub struct Engine {
    config: EngineConfig,
    identity: Identity,
    state: Mutex<State>,
    runtime: Arc<EngineRuntime>,
    tasks: Mutex<Vec<AbortHandle>>,
    stopped: AtomicBool,
    mdns: Mutex<Option<mdns_sd::ServiceDaemon>>,
}

impl Engine {
    /// Validate identity storage and migrate the earlier development library layout.
    /// Daemon locks call this before opening files in the identity directory.
    pub fn prepare_storage(path: &Path) -> Result<()> {
        library::migrate_legacy(path)?;
        security::secure_directory(path)
    }
    pub fn start(config: EngineConfig) -> Result<Arc<Self>> {
        Self::prepare_storage(&config.storage_dir)?;
        let identity = Identity::load(&config.storage_dir)?;
        Self::start_identity(config, identity)
    }
    /// Platforms such as Android can wrap identity bytes in their own keystore.
    /// This path never writes private-key bytes to the filesystem.
    pub fn start_with_identity(
        config: EngineConfig,
        certificate_der: Vec<u8>,
        private_key_pkcs8: Vec<u8>,
    ) -> Result<Arc<Self>> {
        Self::prepare_storage(&config.storage_dir)?;
        Self::start_identity(
            config,
            Identity::from_material(certificate_der, private_key_pkcs8)?,
        )
    }
    fn start_identity(config: EngineConfig, identity: Identity) -> Result<Arc<Self>> {
        ensure!(
            valid_label(&config.name),
            "Use a device name between 1 and 80 characters"
        );
        ensure!(valid_label(&config.platform), "Invalid platform name");
        std::fs::create_dir_all(&config.receive_dir)?;
        ensure!(
            !std::fs::symlink_metadata(&config.receive_dir)?
                .file_type()
                .is_symlink(),
            "Receive directory cannot be a symlink"
        );
        let runtime = Arc::new(EngineRuntime(Some(
            tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()?,
        )));
        let listener = runtime.block_on(TcpListener::bind(format!(
            "{}:{}",
            config.bind_address, config.port
        )))?;
        let port = listener.local_addr()?.port();
        let mut trusted: BTreeMap<String, Peer> =
            match std::fs::read(config.storage_dir.join("trusted.json")) {
                Ok(v) => serde_json::from_slice(&v).context("Read paired devices")?,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
                Err(e) => return Err(e.into()),
            };
        // Runtime readings must never survive a restart, including trust files
        // produced by an older build or edited by another process.
        for p in trusted.values_mut() {
            p.battery = None;
            p.online = false;
        }
        let stored_name = std::fs::read_to_string(config.storage_dir.join("name.txt"))
            .ok()
            .filter(|v| valid_label(v))
            .unwrap_or_else(|| config.name.clone());
        let snapshot = Snapshot {
            invitation_match: None,
            local_device: LocalDevice {
                id: identity.id.clone(),
                name: stored_name,
                platform: config.platform.clone(),
                port,
            },
            peers: trusted
                .values()
                .cloned()
                .map(|mut p| {
                    p.online = false;
                    p
                })
                .collect(),
            pairing_requests: vec![],
            transfers: vec![],
            messages: vec![],
            discovery_running: false,
            receive_directory: config.receive_dir.display().to_string(),
            local_battery: None,
            shared_items: vec![],
            libraries: vec![],
            media: vec![],
        };
        let engine = Arc::new(Self {
            config,
            identity,
            state: Mutex::new(State {
                invitation: None,
                snapshot,
                trusted,
                sessions: HashMap::new(),
                battery_received: HashMap::new(),
                local_battery_received: None,
                local_media: None,
                media_commands: vec![],
            }),
            runtime,
            tasks: Mutex::new(vec![]),
            stopped: AtomicBool::new(false),
            mdns: Mutex::new(None),
        });
        lock(&engine.state).snapshot.shared_items = engine.read_shared_items()?;
        let acceptor = TlsAcceptor::from(engine.identity.server()?);
        let weak = Arc::downgrade(&engine);
        let handle = engine.runtime.spawn(async move {
            let semaphore = Arc::new(Semaphore::new(16));
            loop {
                let Ok((stream, address)) = listener.accept().await else {
                    break;
                };
                let Ok(permit) = semaphore.clone().try_acquire_owned() else {
                    continue;
                };
                let Some(e) = weak.upgrade() else { break };
                if e.stopped.load(Ordering::SeqCst) {
                    break;
                }
                let a = acceptor.clone();
                let runtime = e.runtime.clone();
                let task = runtime.spawn(async move {
                    let _permit = permit;
                    if let Ok(Ok(stream)) =
                        tokio::time::timeout(Duration::from_secs(10), a.accept(stream)).await
                    {
                        let _ = e
                            .run_session(TlsStream::Server(stream), address, None, None)
                            .await;
                    }
                });
                if let Some(e) = weak.upgrade() {
                    e.track_task(task.abort_handle());
                }
            }
        });
        engine.track_task(handle.abort_handle());
        engine.start_discovery();
        engine.start_reconnect();
        Ok(engine)
    }
    pub fn snapshot(&self) -> Snapshot {
        let mut state = lock(&self.state);
        Self::expire_batteries(&mut state, Instant::now());
        state
            .snapshot
            .media
            .retain(|m| now().saturating_sub(m.updated_at) <= 10);
        state.snapshot.clone()
    }
    /// Update this device's battery reading. Publishing is opt-in for each
    /// paired recipient; changes are coalesced and absent readings withdraw it.
    pub fn update_local_battery(&self, status: Option<BatteryStatus>) -> Result<()> {
        ensure!(
            !self.stopped.load(Ordering::SeqCst),
            "OneConnect is stopped"
        );
        if let Some(status) = status {
            ensure!(
                status.level <= 100,
                "Battery percentage must be between 0 and 100"
            );
        }
        let mut state = lock(&self.state);
        ensure!(
            !self.stopped.load(Ordering::SeqCst),
            "OneConnect is stopped"
        );
        Self::record_local_battery(&mut state, status, Instant::now());
        Ok(())
    }
    fn record_local_battery(state: &mut State, status: Option<BatteryStatus>, instant: Instant) {
        // A valid unchanged provider read is still evidence of freshness. Only
        // status changes wake writers; their heartbeat refreshes stable values.
        state.local_battery_received = status.map(|_| instant);
        if state.snapshot.local_battery != status {
            state.snapshot.local_battery = status;
            for session in state.sessions.values() {
                session.battery_changed.notify_one();
            }
        }
    }
    fn expire_batteries(state: &mut State, instant: Instant) {
        if state.snapshot.local_battery.is_none() {
            state.local_battery_received = None;
        } else if !state.local_battery_received.is_some_and(|received| {
            instant.saturating_duration_since(received) < LOCAL_BATTERY_FRESHNESS
        }) {
            Self::record_local_battery(state, None, instant);
        }
        state.battery_received.retain(|peer, received| {
            let fresh = instant.saturating_duration_since(*received) < BATTERY_FRESHNESS;
            if !fresh {
                if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == *peer) {
                    p.battery = None;
                }
            }
            fresh
        });
    }
    fn record_battery(
        state: &mut State,
        peer: &str,
        session: &Session,
        status: Option<BatteryStatus>,
        instant: Instant,
        received_at: u64,
    ) -> Result<()> {
        if let Some(status) = status {
            ensure!(status.level <= 100, "Invalid battery percentage");
        }
        ensure!(
            session.authorized.load(Ordering::SeqCst)
                && state.trusted.get(peer).is_some_and(|p| p.paired)
                && state.sessions.get(peer).is_some_and(|s| s.id == session.id),
            "Unpaired device attempted a protected action"
        );
        let p = state
            .snapshot
            .peers
            .iter_mut()
            .find(|p| p.id == peer)
            .context("Device disconnected")?;
        p.battery = status.map(|status| RemoteBattery {
            level: status.level,
            charging: status.charging,
            updated_at: received_at,
        });
        if status.is_some() {
            state.battery_received.insert(peer.into(), instant);
        } else {
            state.battery_received.remove(peer);
        }
        Ok(())
    }
    pub fn connect(self: &Arc<Self>, address: &str) -> Result<()> {
        self.connect_with_receipt(address).map(|_| ())
    }
    /// Wait for a validated Hello and a registered live session. A single
    /// monotonic deadline bounds TCP, TLS and Hello together.
    pub fn connect_with_receipt(self: &Arc<Self>, address: &str) -> Result<ConnectReceipt> {
        ensure!(
            !self.stopped.load(Ordering::SeqCst),
            "OneConnect is stopped"
        );
        // Numeric endpoints avoid hidden DNS/network fallbacks and work over a tailnet.
        let address: SocketAddr = address
            .parse()
            .context("Enter an address such as 192.168.1.20:53317")?;
        self.runtime
            .block_on(self.clone().connect_async(address, None))
    }
    async fn connect_async(
        self: Arc<Self>,
        address: SocketAddr,
        expected_peer: Option<String>,
    ) -> Result<ConnectReceipt> {
        self.connect_until(
            address,
            expected_peer,
            tokio::time::Instant::now() + CONNECT_TIMEOUT,
        )
        .await
    }
    async fn connect_until(
        self: Arc<Self>,
        address: SocketAddr,
        expected_peer: Option<String>,
        deadline: tokio::time::Instant,
    ) -> Result<ConnectReceipt> {
        let stream = self
            .dial_until(address, expected_peer.as_deref(), deadline)
            .await?;
        self.register_connection(stream, address, deadline, None)
            .await
    }
    async fn dial_until(
        &self,
        address: SocketAddr,
        expected_peer: Option<&str>,
        deadline: tokio::time::Instant,
    ) -> Result<tokio_rustls::client::TlsStream<TcpStream>> {
        ensure!(
            !self.stopped.load(Ordering::SeqCst),
            "OneConnect is stopped"
        );
        let config = self.identity.client()?;
        let stream = tokio::time::timeout_at(deadline, TcpStream::connect(address))
            .await
            .context("Connection timed out")??;
        stream.set_nodelay(true)?;
        let stream = tokio::time::timeout_at(
            deadline,
            TlsConnector::from(config).connect("oneconnect.local".try_into()?, stream),
        )
        .await
        .context("Secure connection timed out")??;
        if let Some(expected) = expected_peer {
            let certificate = stream
                .get_ref()
                .1
                .peer_certificates()
                .and_then(|c| c.first())
                .context("Missing peer identity")?;
            ensure!(
                fingerprint(certificate.as_ref()) == expected,
                "Paired device identity changed"
            );
        }
        Ok(stream)
    }
    async fn register_connection(
        self: Arc<Self>,
        stream: tokio_rustls::client::TlsStream<TcpStream>,
        address: SocketAddr,
        deadline: tokio::time::Instant,
        invitation: Option<invitation::InvitationClaim>,
    ) -> Result<ConnectReceipt> {
        let (ready, receipt) = oneshot::channel();
        let task = self.runtime.spawn({
            let e = self.clone();
            async move {
                e.run_session(TlsStream::Client(stream), address, Some(ready), invitation)
                    .await
            }
        });
        self.track_task(task.abort_handle());
        let mut pending = PendingConnection(Some(task));
        let result = async {
            let receipt = tokio::time::timeout_at(deadline, receipt)
                .await
                .context("Device connection timed out")?
                .context("Device disconnected before its identity was ready")??;
            // Registration and handoff each have a state-lock linearization
            // point. Stop/rejection between them cannot produce a stale receipt.
            let state = lock(&self.state);
            ensure!(
                !self.stopped.load(Ordering::SeqCst),
                "OneConnect is stopped"
            );
            let receipt = Self::connect_receipt(&state, &receipt.peer_id, &receipt.session_id)?;
            pending.detach();
            Ok(receipt)
        }
        .await;
        match result {
            Ok(receipt) => Ok(receipt),
            Err(error) => {
                pending.cancel().await;
                Err(error)
            }
        }
    }
    fn connect_receipt(state: &State, peer: &str, session_id: &str) -> Result<ConnectReceipt> {
        let session = state
            .sessions
            .get(peer)
            .filter(|session| session.id == session_id)
            .context("Device disconnected before its identity was ready")?;
        let peer = state
            .snapshot
            .peers
            .iter()
            .find(|p| p.id == peer && p.online)
            .context("Device disconnected before its identity was ready")?;
        let paired = session.authorized.load(Ordering::SeqCst)
            && peer.paired
            && state.trusted.get(&peer.id).is_some_and(|p| p.paired);
        let pairing_request_id = if paired {
            None
        } else {
            ensure!(
                Instant::now() < session.pairing_deadline,
                "Pairing request expired before the connection was ready"
            );
            Some(
                state
                    .snapshot
                    .pairing_requests
                    .iter()
                    .find(|request| request.id == session.id && request.peer_id == peer.id)
                    .context("Pairing request expired before the connection was ready")?
                    .id
                    .clone(),
            )
        };
        Ok(ConnectReceipt {
            peer_id: peer.id.clone(),
            session_id: session.id.clone(),
            pairing_request_id,
            paired,
        })
    }
    pub fn approve_pairing(&self, request_id: &str) -> Result<()> {
        let (peer, session) = {
            let mut state = lock(&self.state);
            ensure!(
                !self.stopped.load(Ordering::SeqCst),
                "OneConnect is stopped"
            );
            let request = state
                .snapshot
                .pairing_requests
                .iter()
                .find(|r| r.id == request_id)
                .context("Pairing request expired")?;
            let peer = request.peer_id.clone();
            let already_approved = request.approved_locally;
            let session = state
                .sessions
                .get(&peer)
                .filter(|session| session.id == request_id)
                .context("Device disconnected")?
                .clone();
            ensure!(
                Instant::now() < session.pairing_deadline,
                "Pairing request expired"
            );
            if !already_approved {
                // Reserve before recording consent. A full or closed queue
                // leaves the request retryable and never claims approval.
                let permit = session
                    .tx
                    .try_reserve()
                    .context("Device is busy or disconnected; try approving again")?;
                state
                    .snapshot
                    .pairing_requests
                    .iter_mut()
                    .find(|r| r.id == request_id)
                    .expect("request checked under lock")
                    .approved_locally = true;
                session.local_approved.store(true, Ordering::SeqCst);
                permit.send(Frame::Control(Control::PairApprove {
                    session: session.id.clone(),
                }));
            }
            (peer, session)
        };
        self.complete_pairing(&peer, &session)
    }
    pub fn reject_pairing(&self, request_id: &str) -> Result<()> {
        let session = {
            let mut s = lock(&self.state);
            let r = s
                .snapshot
                .pairing_requests
                .iter()
                .find(|r| r.id == request_id)
                .context("Pairing request expired")?
                .clone();
            let session = s
                .sessions
                .get(&r.peer_id)
                .filter(|session| session.id == r.id)
                .cloned()
                .context("Device disconnected")?;
            Self::invalidate_pairing(&mut s, &r.peer_id, &session);
            session
        };
        let _ = session.tx.try_send(Frame::Control(Control::PairReject {
            session: session.id.clone(),
        }));
        for h in lock(&session.abort).drain(..) {
            h.abort();
        }
        self.disconnect_session(&session.id);
        Ok(())
    }
    pub fn unpair(&self, peer: &str) -> Result<()> {
        let (session, persisted) = {
            let mut s = lock(&self.state);
            let session = s.sessions.get(peer).cloned();
            if let Some(session) = &session {
                Self::invalidate_pairing(&mut s, peer, session);
            }
            s.trusted.remove(peer);
            if let Some(p) = s.snapshot.peers.iter_mut().find(|p| p.id == peer) {
                p.paired = false;
                p.battery = None;
                p.permissions.share_battery = false;
                p.permissions.sync_clipboard = false;
                p.permissions.share_library = false;
                p.permissions.share_media = false;
            }
            s.battery_received.remove(peer);
            (session, self.save_trust(&s))
        };
        if let Some(session) = session {
            let _ = session.tx.try_send(Frame::Control(Control::Unpair));
            for h in lock(&session.abort).drain(..) {
                h.abort();
            }
            self.disconnect_session(&session.id);
        }
        persisted
    }
    /// Persist before applying a grant. A failed write leaves the old grant and
    /// active transfers unchanged; callers receive an error and may retry.
    pub fn set_permission(&self, peer: &str, permission: &str, value: &str) -> Result<()> {
        ensure!(
            ["files", "text", "battery", "clipboard", "library", "media"].contains(&permission),
            "Unknown sharing permission"
        );
        let allowed = match value {
            "allow" => true,
            "block" => false,
            _ => bail!("Permission value must be allow or block"),
        };
        let (session, cancelled) = {
            let mut state = lock(&self.state);
            let mut trusted = state.trusted.clone();
            let paired = trusted
                .get_mut(peer)
                .filter(|p| p.paired)
                .context("Pair this device before changing its sharing permissions")?;
            match permission {
                "files" => paired.permissions.receive_files = allowed,
                "text" => paired.permissions.receive_text = allowed,
                "battery" => paired.permissions.share_battery = allowed,
                "clipboard" => paired.permissions.sync_clipboard = allowed,
                "library" => paired.permissions.share_library = allowed,
                "media" => paired.permissions.share_media = allowed,
                _ => unreachable!(),
            }
            let permissions = paired.permissions.clone();
            self.save_trust_map(&trusted)
                .context("Could not save sharing permission; previous setting is unchanged")?;
            state.trusted = trusted;
            if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == peer) {
                p.permissions = permissions;
            }
            let mut cancelled = vec![];
            if permission == "files" && !allowed {
                for transfer in &mut state.snapshot.transfers {
                    if transfer.peer_id == peer
                        && transfer.direction == "receive"
                        && transfer.status == "receiving"
                    {
                        transfer.status = "cancelled".into();
                        transfer.error = Some("Incoming files from this device are blocked".into());
                        cancelled.push(transfer.id.clone());
                    }
                }
            }
            (state.sessions.get(peer).cloned(), cancelled)
        };
        if let Some(session) = session {
            if permission == "media" && !allowed {
                let _ = session
                    .tx
                    .try_send(Frame::Control(Control::Media { status: None }));
            }
            if permission == "battery" {
                session.battery_changed.notify_one();
            }
            if permission == "files" && !allowed {
                session.incoming_changed.notify_one();
                for id in cancelled {
                    let sender = session.tx.clone();
                    let task = self.runtime.spawn(async move {
                        let _ = sender
                            .send(Frame::Control(Control::FileResult {
                                id,
                                ok: false,
                                error: Some(FILE_PERMISSION_DENIED.into()),
                            }))
                            .await;
                    });
                    self.track_task(task.abort_handle());
                }
            }
        }
        Ok(())
    }
    pub fn rename_local(&self, name: &str) -> Result<()> {
        ensure!(
            valid_label(name),
            "Use a device name between 1 and 80 characters"
        );
        security::atomic_write(&self.config.storage_dir.join("name.txt"), name.as_bytes())?;
        lock(&self.state).snapshot.local_device.name = name.into();
        if let Some(daemon) = lock(&self.mdns).as_ref() {
            let local = self.snapshot().local_device;
            let properties = [
                ("id", local.id.as_str()),
                ("name", local.name.as_str()),
                ("platform", local.platform.as_str()),
                ("version", "2"),
            ];
            let service = mdns_sd::ServiceInfo::new(
                SERVICE_TYPE,
                &format!("OneConnect-{}", &local.id[..12]),
                &format!("oneconnect-{}.local.", &local.id[..12]),
                "",
                local.port,
                &properties[..],
            )?;
            daemon.register(service.enable_addr_auto())?;
        }
        Ok(())
    }
    pub fn send_text(&self, peer: &str, text: &str, kind: &str) -> Result<String> {
        ensure!(
            !text.is_empty() && text.len() <= protocol::MAX_TEXT,
            "Text must contain 1–32768 bytes"
        );
        ensure!(
            ["text", "clipboard", "clipboardSync", "link"].contains(&kind),
            "Unsupported message kind"
        );
        let s = self.authorized_session(peer)?;
        if kind == "clipboardSync" {
            ensure!(
                lock(&self.state)
                    .trusted
                    .get(peer)
                    .is_some_and(|p| p.permissions.sync_clipboard),
                "Enable synced clipboard for this device first"
            );
        }
        let id = uuid::Uuid::new_v4().to_string();
        let control = Control::Text {
            id: id.clone(),
            text: text.into(),
            kind: kind.into(),
        };
        ensure!(
            serde_json::to_vec(&control)?.len() < protocol::CHUNK_SIZE,
            "Text is too large after encoding"
        );
        s.tx.try_send(Frame::Control(control))
            .context("Device is busy or disconnected")?;
        Ok(id)
    }
    pub fn send_file(self: &Arc<Self>, peer: &str, path: &Path) -> Result<String> {
        self.send_file_kind(peer, path, false, None)
    }
    fn send_file_kind(
        self: &Arc<Self>,
        peer: &str,
        path: &Path,
        library: bool,
        shared_name: Option<&str>,
    ) -> Result<String> {
        let session = self.authorized_session(peer)?;
        let metadata = std::fs::metadata(path).context("Read selected file")?;
        ensure!(metadata.is_file(), "Select a regular file");
        ensure!(
            metadata.len() <= protocol::MAX_FILE_SIZE,
            "File exceeds the 10 GiB transfer limit"
        );
        let name = shared_name
            .or_else(|| path.file_name().and_then(|n| n.to_str()))
            .context("File name must be valid Unicode")?
            .to_string();
        protocol::validate_file_name(&name)?;
        let id = uuid::Uuid::new_v4();
        let id_text = id.to_string();
        self.add_transfer(Transfer {
            id: id_text.clone(),
            peer_id: peer.into(),
            file_name: name.clone(),
            total_bytes: metadata.len(),
            transferred_bytes: 0,
            direction: "send".into(),
            status: "hashing".into(),
            error: None,
        })?;
        let e = self.clone();
        let path = path.to_path_buf();
        let peer = peer.to_string();
        let task = self.runtime.spawn(async move {
            let sender = session.tx.clone();
            if let Err(err) = e
                .send_file_async(&peer, session, id, &path, (&name, metadata.len()), library)
                .await
            {
                if e.transfer_status(&id.to_string()) != "failed" {
                    e.update_transfer(&id.to_string(), "failed", None, Some(err.to_string()));
                }
                let _ = sender
                    .send(Frame::Control(Control::Cancel { id: id.to_string() }))
                    .await;
            }
        });
        self.track_task(task.abort_handle());
        Ok(id_text)
    }
    pub fn cancel_transfer(&self, id: &str) -> Result<()> {
        let peer = {
            let mut s = lock(&self.state);
            let t = s
                .snapshot
                .transfers
                .iter_mut()
                .find(|t| t.id == id)
                .context("Transfer not found")?;
            ensure!(
                !["complete", "failed", "cancelled"].contains(&t.status.as_str()),
                "Transfer already finished"
            );
            t.status = "cancelled".into();
            t.peer_id.clone()
        };
        if let Some(s) = lock(&self.state).sessions.get(&peer) {
            let _ =
                s.tx.try_send(Frame::Control(Control::Cancel { id: id.into() }));
        }
        Ok(())
    }
    pub fn stop(&self) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Some(m) = lock(&self.mdns).take() {
            let _ = m.shutdown();
        }
        for session in lock(&self.state).sessions.values() {
            for h in lock(&session.abort).drain(..) {
                h.abort();
            }
        }
        for h in lock(&self.tasks).drain(..) {
            h.abort();
        }
        let mut state = lock(&self.state);
        state.sessions.clear();
        state.invitation = None;
        state.snapshot.invitation_match = None;
        state.snapshot.media.clear();
        state.media_commands.clear();
        state.local_media = None;
        state.snapshot.libraries.clear();
        state.snapshot.discovery_running = false;
        state.snapshot.pairing_requests.clear();
        state.snapshot.local_battery = None;
        state.local_battery_received = None;
        state.battery_received.clear();
        for p in &mut state.snapshot.peers {
            p.online = false;
            p.battery = None;
        }
        for t in &mut state.snapshot.transfers {
            if !["complete", "failed", "cancelled"].contains(&t.status.as_str()) {
                t.status = "failed".into();
                t.error = Some("OneConnect stopped".into());
            }
        }
    }
    fn authorized_session(&self, peer: &str) -> Result<Arc<Session>> {
        let state = lock(&self.state);
        let s = state.sessions.get(peer).context("Device is offline")?;
        ensure!(
            state.trusted.contains_key(peer) && s.authorized.load(Ordering::SeqCst),
            "Pair this device and verify the code on both screens first"
        );
        Ok(s.clone())
    }
    fn save_trust(&self, state: &State) -> Result<()> {
        self.save_trust_map(&state.trusted)
    }
    fn save_trust_map(&self, trusted: &BTreeMap<String, Peer>) -> Result<()> {
        security::atomic_write(
            &self.config.storage_dir.join("trusted.json"),
            &Self::encode_trust(trusted)?,
        )
    }
    fn encode_trust(trusted: &BTreeMap<String, Peer>) -> Result<Vec<u8>> {
        let mut value = serde_json::to_value(trusted)?;
        for peer in value
            .as_object_mut()
            .context("Invalid trust map")?
            .values_mut()
        {
            // Peer is also the public snapshot model. Runtime telemetry must not
            // be serialized into the persistent trust record.
            peer.as_object_mut()
                .context("Invalid paired device")?
                .remove("battery");
        }
        Ok(serde_json::to_vec(&value)?)
    }
    fn complete_pairing(&self, peer: &str, session: &Session) -> Result<()> {
        if !session.local_approved.load(Ordering::SeqCst)
            || !session.remote_approved.load(Ordering::SeqCst)
        {
            return Ok(());
        }
        let mut state = lock(&self.state);
        ensure!(
            !self.stopped.load(Ordering::SeqCst),
            "OneConnect is stopped"
        );
        ensure!(
            state
                .sessions
                .get(peer)
                .is_some_and(|current| current.id == session.id),
            "Pairing session expired"
        );
        // The local approval and reader can observe both approvals together.
        // Once this same session finished, a second completion is harmless and
        // must not tear down the newly paired connection or rewrite its grants.
        if session.authorized.load(Ordering::SeqCst)
            && state.trusted.get(peer).is_some_and(|p| p.paired)
            && state
                .snapshot
                .peers
                .iter()
                .any(|p| p.id == peer && p.paired)
        {
            return Ok(());
        }
        ensure!(
            Instant::now() < session.pairing_deadline,
            "Pairing request expired"
        );
        ensure!(
            state
                .snapshot
                .pairing_requests
                .iter()
                .any(|request| request.peer_id == peer && request.id == session.id),
            "Pairing request expired"
        );
        let p = state
            .snapshot
            .peers
            .iter()
            .find(|p| p.id == peer)
            .context("Device disconnected")?;
        let mut p = p.clone();
        p.paired = true;
        let mut trusted = state.trusted.clone();
        trusted.insert(peer.into(), p);
        self.save_trust_map(&trusted)?;
        state.trusted = trusted;
        if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == peer) {
            p.paired = true;
        }
        state
            .snapshot
            .pairing_requests
            .retain(|r| r.id != session.id);
        session.authorized.store(true, Ordering::SeqCst);
        session.battery_changed.notify_one();
        Ok(())
    }
    fn invalidate_pairing(state: &mut State, peer: &str, session: &Session) {
        // This is the revocation boundary, before any transport cleanup. A
        // callback which already saw both approvals must fail its exact-request
        // check while a replacement request remains untouched.
        state
            .snapshot
            .pairing_requests
            .retain(|request| !(request.peer_id == peer && request.id == session.id));
        session.authorized.store(false, Ordering::SeqCst);
    }
    fn add_transfer(&self, t: Transfer) -> Result<()> {
        let mut s = lock(&self.state);
        Self::add_transfer_locked(&mut s, t)
    }
    fn add_transfer_locked(s: &mut State, t: Transfer) -> Result<()> {
        ensure!(
            !s.snapshot
                .transfers
                .iter()
                .any(|existing| existing.id == t.id),
            "Transfer identifier already exists"
        );
        ensure!(
            s.snapshot
                .transfers
                .iter()
                .filter(
                    |t| ["hashing", "queued", "sending", "receiving"].contains(&t.status.as_str())
                )
                .count()
                < 16,
            "Too many active transfers"
        );
        if s.snapshot.transfers.len() >= HISTORY_LIMIT {
            if let Some(i) = s
                .snapshot
                .transfers
                .iter()
                .position(|t| ["complete", "failed", "cancelled"].contains(&t.status.as_str()))
            {
                s.snapshot.transfers.remove(i);
            }
        }
        s.snapshot.transfers.push(t);
        Ok(())
    }
    fn track_task(&self, handle: AbortHandle) {
        let mut tasks = lock(&self.tasks);
        if self.stopped.load(Ordering::SeqCst) {
            handle.abort();
            return;
        }
        tasks.retain(|t| !t.is_finished());
        tasks.push(handle);
    }
    fn update_transfer(&self, id: &str, status: &str, bytes: Option<u64>, error: Option<String>) {
        if let Some(t) = lock(&self.state)
            .snapshot
            .transfers
            .iter_mut()
            .find(|t| t.id == id)
        {
            if ["cancelled", "failed", "complete"].contains(&t.status.as_str()) {
                return;
            }
            t.status = status.into();
            if let Some(b) = bytes {
                t.transferred_bytes = b;
            }
            t.error = error;
        }
    }
    fn transfer_status(&self, id: &str) -> String {
        lock(&self.state)
            .snapshot
            .transfers
            .iter()
            .find(|t| t.id == id)
            .map(|t| t.status.clone())
            .unwrap_or_else(|| "cancelled".into())
    }
    fn disconnect_session(&self, id: &str) {
        let mut s = lock(&self.state);
        let peer = s
            .sessions
            .iter()
            .find(|(_, v)| v.id == id)
            .map(|(p, _)| p.clone());
        if let Some(peer) = peer {
            if s.snapshot
                .invitation_match
                .as_ref()
                .is_some_and(|matched| matched.session_id == id)
            {
                if let Some(matched) = s.snapshot.invitation_match.as_mut() {
                    matched.active = false;
                }
            }
            s.sessions.remove(&peer);
            s.snapshot.pairing_requests.retain(|r| r.peer_id != peer);
            if let Some(p) = s.snapshot.peers.iter_mut().find(|p| p.id == peer) {
                p.online = false;
                p.battery = None;
            }
            s.media_commands.retain(|c| c.peer_id != peer);
            s.snapshot.media.retain(|m| m.peer_id != peer);
            s.snapshot.libraries.retain(|m| m.peer_id != peer);
            s.battery_received.remove(&peer);
            for t in &mut s.snapshot.transfers {
                if t.peer_id == peer
                    && !["complete", "failed", "cancelled"].contains(&t.status.as_str())
                {
                    t.status = "failed".into();
                    t.error = Some("Device disconnected".into());
                }
            }
        }
    }
}

struct Incoming {
    file: tokio::fs::File,
    temp: PathBuf,
    name: String,
    size: u64,
    bytes: u64,
    expected_hash: String,
    hasher: Sha256,
}
impl Drop for Incoming {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.temp);
    }
}
impl Engine {
    async fn run_session(
        self: Arc<Self>,
        stream: TlsStream<TcpStream>,
        address: SocketAddr,
        mut readiness: Option<oneshot::Sender<Result<ConnectReceipt>>>,
        invitation: Option<invitation::InvitationClaim>,
    ) -> Result<()> {
        let result = self
            .run_session_inner(stream, address, &mut readiness, invitation)
            .await;
        if let Some(ready) = readiness {
            let error = result
                .as_ref()
                .err()
                .map(|error| format!("{error:#}"))
                .unwrap_or_else(|| "Device disconnected before its identity was ready".into());
            let _ = ready.send(Err(anyhow::anyhow!(error)));
        }
        result
    }
    async fn run_session_inner(
        self: Arc<Self>,
        mut stream: TlsStream<TcpStream>,
        address: SocketAddr,
        readiness: &mut Option<oneshot::Sender<Result<ConnectReceipt>>>,
        invitation: Option<invitation::InvitationClaim>,
    ) -> Result<()> {
        let accepts_invitation = matches!(&stream, TlsStream::Server(_));
        let (cert, exporter) = match &stream {
            TlsStream::Client(s) => (
                s.get_ref()
                    .1
                    .peer_certificates()
                    .and_then(|v| v.first())
                    .context("Missing peer certificate")?
                    .to_vec(),
                s.get_ref().1.export_keying_material(
                    [0u8; 32],
                    b"EXPORTER-OneConnect-Pair-v1",
                    None,
                )?,
            ),
            TlsStream::Server(s) => (
                s.get_ref()
                    .1
                    .peer_certificates()
                    .and_then(|v| v.first())
                    .context("Missing peer certificate")?
                    .to_vec(),
                s.get_ref().1.export_keying_material(
                    [0u8; 32],
                    b"EXPORTER-OneConnect-Pair-v1",
                    None,
                )?,
            ),
        };
        let peer_id = fingerprint(&cert);
        ensure!(
            peer_id != self.identity.id,
            "Cannot connect a device to itself"
        );
        let local = self.snapshot().local_device;
        let trusted = lock(&self.state).trusted.contains_key(&peer_id);
        let expected_invitation = invitation.as_ref().map(|claim| claim.id.clone());
        protocol::write_frame(
            &mut stream,
            Frame::Control(Control::Hello {
                version: protocol::VERSION,
                id: local.id.clone(),
                name: local.name,
                platform: local.platform,
                port: local.port,
                paired: trusted,
                invitation,
            }),
        )
        .await?;
        let hello =
            tokio::time::timeout(Duration::from_secs(10), protocol::read_frame(&mut stream))
                .await??;
        let Frame::Control(Control::Hello {
            version,
            id,
            name,
            platform,
            port,
            paired,
            invitation,
        }) = hello
        else {
            bail!("Expected device identity");
        };
        ensure!(version == protocol::VERSION, "Unsupported protocol version");
        ensure!(
            accepts_invitation || invitation.is_none(),
            "Unexpected pairing invitation"
        );
        ensure!(
            id == peer_id,
            "Device identity does not match its certificate"
        );
        ensure!(
            valid_label(&name) && valid_label(&platform) && port != 0,
            "Invalid device identity"
        );
        let session_id = hex::encode(exporter);
        let mut transcript = Sha256::new();
        transcript.update(b"oneconnect-pair-v1");
        let mut ids = [local.id.as_str(), peer_id.as_str()];
        ids.sort_unstable();
        for id in ids {
            transcript.update(id.as_bytes());
        }
        transcript.update(exporter);
        let hash = transcript.finalize();
        let code = u64::from_be_bytes(hash[..8].try_into()?) % 10_000_000_000;
        let code = format!("{:05} {:05}", code / 100_000, code % 100_000);
        let (tx, mut rx) = mpsc::channel(32);
        let session = Arc::new(Session {
            id: session_id.clone(),
            pairing_deadline: Instant::now() + PAIRING_TIMEOUT,
            tx,
            authorized: AtomicBool::new(false),
            local_approved: AtomicBool::new(false),
            remote_approved: AtomicBool::new(false),
            abort: Mutex::new(vec![]),
            incoming_changed: tokio::sync::Notify::new(),
            battery_changed: tokio::sync::Notify::new(),
        });
        let mut accepted_invitation = None;
        {
            let mut state = lock(&self.state);
            ensure!(
                !self.stopped.load(Ordering::SeqCst),
                "OneConnect is stopped"
            );
            let invitation_id = invitation
                .as_ref()
                .map(|claim| Self::consume_invitation(&mut state, claim))
                .transpose()?;
            accepted_invitation.clone_from(&invitation_id);
            ensure!(state.sessions.len() < 16, "Too many device sessions");
            ensure!(
                !state.sessions.contains_key(&peer_id),
                "Device already connected"
            );
            ensure!(
                state.snapshot.peers.iter().any(|p| p.id == peer_id)
                    || state.snapshot.peers.len() < 256,
                "Too many discovered devices"
            );
            // Trust may change while Hello is in flight. Registration uses the
            // current persisted decision, never the earlier advertised flag.
            let trusted = state.trusted.get(&peer_id).is_some_and(|p| p.paired);
            session
                .authorized
                .store(trusted && paired, Ordering::SeqCst);
            if trusted && !paired {
                state.trusted.remove(&peer_id);
                self.save_trust(&state)?;
            }
            let mut permissions = state
                .snapshot
                .peers
                .iter()
                .find(|p| p.id == peer_id)
                .map(|p| p.permissions.clone())
                .unwrap_or_default();
            // A new pairing requires a new disclosure decision. Retaining an
            // old battery opt-in after either side forgets trust is unsafe.
            if !(trusted && paired) {
                permissions.share_battery = false;
                permissions.sync_clipboard = false;
                permissions.share_library = false;
                permissions.share_media = false;
            }
            let peer = Peer {
                id: peer_id.clone(),
                name: name.clone(),
                platform,
                address: SocketAddr::new(address.ip(), port).to_string(),
                paired: trusted && paired,
                online: true,
                last_seen: now(),
                battery: None,
                permissions,
            };
            if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == peer_id) {
                *p = peer;
            } else {
                ensure!(
                    state.snapshot.peers.len() < 256,
                    "Too many discovered devices"
                );
                state.snapshot.peers.push(peer);
            }
            if !session.authorized.load(Ordering::SeqCst) {
                state.snapshot.pairing_requests.push(PairingRequest {
                    id: session_id.clone(),
                    peer_id: peer_id.clone(),
                    peer_name: name,
                    verification_code: code,
                    approved_locally: false,
                });
            }
            state.sessions.insert(peer_id.clone(), session.clone());
            if let Some(invitation_id) = invitation_id {
                state.snapshot.invitation_match = Some(InvitationMatch {
                    invitation_id,
                    peer_id: peer_id.clone(),
                    session_id: session_id.clone(),
                    active: true,
                });
            }
        }
        let _cleanup = SessionCleanup {
            engine: self.clone(),
            session: session.clone(),
        };
        if let Some(id) = accepted_invitation {
            protocol::write_frame(
                &mut stream,
                Frame::Control(Control::InvitationAccepted {
                    id,
                    session: session.id.clone(),
                }),
            )
            .await?;
        }
        if let Some(expected) = expected_invitation {
            let acknowledgement =
                tokio::time::timeout(Duration::from_secs(10), protocol::read_frame(&mut stream))
                    .await
                    .context("Pairing code was not accepted. Ask for a new code.")?
                    .context("Pairing code was not accepted. Ask for a new code.")?;
            ensure!(
                matches!(acknowledgement, Frame::Control(Control::InvitationAccepted { id, session: acknowledged })
                if id == expected && acknowledged == session.id),
                "Pairing code was not accepted. Ask for a new code."
            );
        }
        let (read, mut write) = tokio::io::split(stream);
        let writer_engine = Arc::downgrade(&self);
        let writer_peer = peer_id.clone();
        let writer_session = session.clone();
        let writer = tokio::spawn(async move {
            let mut battery = BatteryDispatch::default();
            let mut battery_due = Instant::now();
            loop {
                let frame = tokio::select! {
                    frame = rx.recv() => match frame { Some(frame) => Some(frame), None => break },
                    _ = writer_session.battery_changed.notified() => {
                        battery_due = Instant::now();
                        None
                    },
                    _ = tokio::time::sleep_until(tokio::time::Instant::from_std(battery_due)) => {
                        let Some(engine) = writer_engine.upgrade() else { break };
                        if engine.stopped.load(Ordering::SeqCst) { break; }
                        let instant = Instant::now();
                        let (frame, next) = battery.prepare(
                            &mut lock(&engine.state), &writer_peer, &writer_session, instant
                        );
                        battery_due = instant + next;
                        frame
                    }
                };
                let Some(mut frame) = frame else { continue };
                if let Some(engine) = writer_engine.upgrade() {
                    let state = lock(&engine.state);
                    if matches!(&frame, Frame::Control(Control::Media { .. }))
                        && !state
                            .trusted
                            .get(&writer_peer)
                            .is_some_and(|p| p.permissions.share_media)
                    {
                        frame = Frame::Control(Control::Media { status: None });
                    }
                    if matches!(&frame, Frame::Control(Control::Text { kind, .. }) if kind == "clipboardSync")
                        && !state
                            .trusted
                            .get(&writer_peer)
                            .is_some_and(|p| p.permissions.sync_clipboard)
                    {
                        continue;
                    }
                }
                if protocol::write_frame(&mut write, frame).await.is_err() {
                    break;
                }
            }
        });
        let ping_tx = session.tx.clone();
        let heartbeat = tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(25)).await;
                if ping_tx.send(Frame::Control(Control::Ping)).await.is_err() {
                    break;
                }
            }
        });
        let e = self.clone();
        let p = peer_id.clone();
        let s = session.clone();
        let reader = tokio::spawn(async move { e.read_session(read, &p, s).await });
        lock(&session.abort).extend([
            reader.abort_handle(),
            writer.abort_handle(),
            heartbeat.abort_handle(),
        ]);
        if readiness.is_some() {
            let state = lock(&self.state);
            ensure!(
                !self.stopped.load(Ordering::SeqCst),
                "OneConnect is stopped"
            );
            let receipt = Self::connect_receipt(&state, &peer_id, &session_id)?;
            readiness
                .take()
                .expect("readiness sender checked")
                .send(Ok(receipt))
                .map_err(|_| anyhow::anyhow!("Connection attempt was cancelled"))?;
        }
        let outcome = reader.await;
        writer.abort();
        heartbeat.abort();
        outcome.context("Device session ended")?
    }
    async fn read_session<R: tokio::io::AsyncRead + Unpin>(
        self: &Arc<Self>,
        mut read: R,
        peer: &str,
        session: Arc<Session>,
    ) -> Result<()> {
        let mut incoming: HashMap<String, Incoming> = HashMap::new();
        let mut seen = HashSet::new();
        let mut last_library_request: Option<Instant> = None;
        loop {
            ensure!(!self.stopped.load(Ordering::SeqCst), "OneConnect stopped");
            ensure!(
                session.authorized.load(Ordering::SeqCst)
                    || Instant::now() < session.pairing_deadline,
                "Pairing expired"
            );
            // Preserve a partially read frame while reacting to local revocation.
            let pending =
                tokio::time::timeout(Duration::from_secs(75), protocol::read_frame(&mut read));
            tokio::pin!(pending);
            let pairing_expiry =
                tokio::time::sleep_until(tokio::time::Instant::from_std(session.pairing_deadline));
            tokio::pin!(pairing_expiry);
            let frame = loop {
                tokio::select! {
                    result=&mut pending=>break result.context("Device timed out")??,
                    _=session.incoming_changed.notified()=>{incoming.retain(|id,_|self.transfer_status(id)!="cancelled");}
                    _=&mut pairing_expiry, if !session.authorized.load(Ordering::SeqCst)=>{
                        // Consent may have completed while this read was waiting.
                        ensure!(session.authorized.load(Ordering::SeqCst), "Pairing expired");
                    }
                }
            };
            // A frame and expiry can become ready together. Check again before
            // applying any approval or protected operation from that frame.
            ensure!(
                session.authorized.load(Ordering::SeqCst)
                    || Instant::now() < session.pairing_deadline,
                "Pairing expired"
            );
            if let Some(p) = lock(&self.state)
                .snapshot
                .peers
                .iter_mut()
                .find(|p| p.id == peer)
            {
                p.last_seen = now();
            }
            match frame {
                Frame::Control(Control::Ping) => {
                    session.tx.send(Frame::Control(Control::Pong)).await?;
                }
                Frame::Control(Control::Pong) => {}
                Frame::Control(Control::PairApprove { session: id }) => {
                    ensure!(id == session.id, "Stale pairing approval");
                    ensure!(
                        !session.authorized.load(Ordering::SeqCst),
                        "Unexpected pairing approval"
                    );
                    session.remote_approved.store(true, Ordering::SeqCst);
                    self.complete_pairing(peer, &session)?;
                }
                Frame::Control(Control::PairReject { session: id }) => {
                    ensure!(id == session.id, "Stale pairing rejection");
                    let mut state = lock(&self.state);
                    ensure!(
                        state
                            .sessions
                            .get(peer)
                            .is_some_and(|current| current.id == session.id),
                        "Stale device session"
                    );
                    Self::invalidate_pairing(&mut state, peer, &session);
                    bail!("Pairing rejected");
                }
                Frame::Control(Control::Unpair) => {
                    let mut s = lock(&self.state);
                    ensure!(
                        s.sessions
                            .get(peer)
                            .is_some_and(|current| current.id == session.id),
                        "Stale device session"
                    );
                    Self::invalidate_pairing(&mut s, peer, &session);
                    s.trusted.remove(peer);
                    if let Some(p) = s.snapshot.peers.iter_mut().find(|p| p.id == peer) {
                        p.paired = false;
                        p.battery = None;
                        p.permissions.share_battery = false;
                        p.permissions.sync_clipboard = false;
                        p.permissions.share_library = false;
                        p.permissions.share_media = false;
                    }
                    s.battery_received.remove(peer);
                    self.save_trust(&s)?;
                    bail!("Device removed pairing");
                }
                Frame::Control(Control::Hello { .. } | Control::InvitationAccepted { .. }) => {
                    bail!("Unexpected identity message")
                }
                frame => {
                    ensure!(
                        session.authorized.load(Ordering::SeqCst)
                            && lock(&self.state).trusted.contains_key(peer),
                        "Unpaired device attempted a protected action"
                    );
                    match frame {
                        Frame::Control(Control::Media { status }) => {
                            if let Some(status) = &status {
                                media::validate(status)?;
                            }
                            let mut state = lock(&self.state);
                            state.snapshot.media.retain(|m| m.peer_id != peer);
                            if let Some(status) = status {
                                state.snapshot.media.push(RemoteMedia {
                                    peer_id: peer.into(),
                                    status,
                                    updated_at: now(),
                                    error: None,
                                });
                            }
                        }
                        Frame::Control(Control::MediaCommand {
                            session_id,
                            action,
                            position_ms,
                        }) => {
                            let command = MediaCommand {
                                peer_id: peer.into(),
                                session_id,
                                action,
                                position_ms,
                            };
                            if self.media_command_allowed(&command) {
                                let mut state = lock(&self.state);
                                if state.media_commands.len() < 32 {
                                    state.media_commands.push(command);
                                }
                            } else {
                                let _ = session.tx.try_send(Frame::Control(Control::MediaResult {
                                    error: Some(
                                        "Media control is unavailable or has been turned off"
                                            .into(),
                                    ),
                                }));
                            }
                        }
                        Frame::Control(Control::MediaResult { error }) => {
                            ensure!(
                                error.as_ref().is_none_or(|v| v.len() <= 1024),
                                "Invalid media result"
                            );
                            if let Some(media) = lock(&self.state)
                                .snapshot
                                .media
                                .iter_mut()
                                .find(|m| m.peer_id == peer)
                            {
                                media.error = error;
                            }
                        }
                        Frame::Control(Control::LibraryList { id, offset }) => {
                            ensure!(
                                last_library_request
                                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(100)),
                                "Library requests are too frequent"
                            );
                            last_library_request = Some(Instant::now());
                            uuid::Uuid::parse_str(&id)?;
                            let (items, next_offset, error) = match self.library_page(peer, offset)
                            {
                                Ok((items, next)) => (items, next, None),
                                Err(error) => (vec![], None, Some(error.to_string())),
                            };
                            session.tx.try_send(Frame::Control(Control::LibraryPage {
                                id,
                                items,
                                next_offset,
                                error,
                            }))?;
                        }
                        Frame::Control(Control::LibraryPage {
                            id,
                            items,
                            next_offset,
                            error,
                        }) => {
                            ensure!(
                                items.len() <= 40
                                    && next_offset.is_none_or(|n| n < 200)
                                    && error.as_ref().is_none_or(|e| e.len() <= 300),
                                "Invalid library page"
                            );
                            for item in &items {
                                uuid::Uuid::parse_str(&item.id)?;
                                protocol::validate_file_name(&item.name)?;
                                ensure!(
                                    item.size <= protocol::MAX_FILE_SIZE,
                                    "Invalid shared file"
                                );
                            }
                            let mut state = lock(&self.state);
                            if let Some(page) = state
                                .snapshot
                                .libraries
                                .iter_mut()
                                .find(|p| p.peer_id == peer && p.request_id == id)
                            {
                                page.items = items;
                                page.next_offset = next_offset;
                                page.error = error;
                                page.loading = false;
                            }
                        }
                        Frame::Control(Control::LibraryDownload { id, item_id }) => {
                            ensure!(
                                last_library_request
                                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(100)),
                                "Library requests are too frequent"
                            );
                            last_library_request = Some(Instant::now());
                            uuid::Uuid::parse_str(&id)?;
                            let error = self
                                .serve_shared_file(peer, &item_id)
                                .err()
                                .map(|e| e.to_string());
                            session
                                .tx
                                .try_send(Frame::Control(Control::LibraryResult { id, error }))?;
                        }
                        Frame::Control(Control::LibraryResult { id, error }) => {
                            uuid::Uuid::parse_str(&id)?;
                            ensure!(
                                error.as_ref().is_none_or(|e| e.len() <= 300),
                                "Invalid library reply"
                            );
                            if let Some(error) = error {
                                if let Some(page) = lock(&self.state)
                                    .snapshot
                                    .libraries
                                    .iter_mut()
                                    .find(|p| p.peer_id == peer)
                                {
                                    page.error = Some(error);
                                }
                            }
                        }
                        Frame::Control(Control::Battery { status }) => {
                            Self::record_battery(
                                &mut lock(&self.state),
                                peer,
                                &session,
                                status,
                                Instant::now(),
                                now(),
                            )?;
                        }
                        Frame::Control(Control::Text { id, text, kind }) => {
                            uuid::Uuid::parse_str(&id)?;
                            ensure!(
                                seen.len() < 4096 && seen.insert(id.clone()),
                                "Repeated message identifier"
                            );
                            ensure!(
                                !text.is_empty()
                                    && text.len() <= protocol::MAX_TEXT
                                    && ["text", "clipboard", "clipboardSync", "link"]
                                        .contains(&kind.as_str()),
                                "Invalid shared text"
                            );
                            let mut s = lock(&self.state);
                            if kind == "clipboardSync"
                                && !s
                                    .trusted
                                    .get(peer)
                                    .is_some_and(|p| p.permissions.sync_clipboard)
                            {
                                continue;
                            }
                            if !s
                                .trusted
                                .get(peer)
                                .is_some_and(|p| p.permissions.receive_text)
                            {
                                continue;
                            }
                            while !s.snapshot.messages.is_empty()
                                && (s.snapshot.messages.len() >= HISTORY_LIMIT
                                    || s.snapshot
                                        .messages
                                        .iter()
                                        .map(|m| m.text.len())
                                        .sum::<usize>()
                                        + text.len()
                                        > 256 * 1024)
                            {
                                s.snapshot.messages.remove(0);
                            }
                            s.snapshot.messages.push(Message {
                                id,
                                peer_id: peer.into(),
                                text,
                                kind,
                                received_at: now(),
                            });
                        }
                        Frame::Control(Control::FileOffer {
                            id,
                            name,
                            size,
                            sha256,
                        }) => {
                            uuid::Uuid::parse_str(&id)?;
                            ensure!(
                                seen.len() < 4096 && seen.insert(id.clone()),
                                "Repeated transfer identifier"
                            );
                            protocol::validate_file_name(&name)?;
                            ensure!(
                                size <= protocol::MAX_FILE_SIZE
                                    && sha256.len() == 64
                                    && hex::decode(&sha256)?.len() == 32,
                                "Invalid file manifest"
                            );
                            let permit = session.tx.reserve().await?;
                            let accepted = (|| -> Result<Option<Incoming>> {
                                let mut state = lock(&self.state);
                                if !state
                                    .trusted
                                    .get(peer)
                                    .is_some_and(|p| p.permissions.receive_files)
                                {
                                    permit.send(Frame::Control(Control::FileResult {
                                        id: id.clone(),
                                        ok: false,
                                        error: Some(FILE_PERMISSION_DENIED.into()),
                                    }));
                                    return Ok(None);
                                }
                                ensure!(incoming.len() < 4, "Too many incoming files");
                                let temp = self
                                    .config
                                    .receive_dir
                                    .join(format!(".oneconnect-{}.part", uuid::Uuid::new_v4()));
                                let mut options = std::fs::OpenOptions::new();
                                options.write(true).create_new(true);
                                #[cfg(unix)]
                                {
                                    use std::os::unix::fs::OpenOptionsExt;
                                    options.mode(0o600);
                                }
                                let file = options.open(&temp)?;
                                let pending = Incoming {
                                    file: tokio::fs::File::from_std(file),
                                    temp,
                                    name: name.clone(),
                                    size,
                                    bytes: 0,
                                    expected_hash: sha256,
                                    hasher: Sha256::new(),
                                };
                                Self::add_transfer_locked(
                                    &mut state,
                                    Transfer {
                                        id: id.clone(),
                                        peer_id: peer.into(),
                                        file_name: name,
                                        total_bytes: size,
                                        transferred_bytes: 0,
                                        direction: "receive".into(),
                                        status: "receiving".into(),
                                        error: None,
                                    },
                                )?;
                                // Queue acceptance before a concurrent revocation
                                // can queue its negative completion.
                                permit.send(Frame::Control(Control::FileAccept { id: id.clone() }));
                                Ok(Some(pending))
                            })()?;
                            if let Some(pending) = accepted {
                                incoming.insert(id, pending);
                            }
                        }
                        Frame::Control(Control::FileAccept { id }) => {
                            let terminal = {
                                let mut state = lock(&self.state);
                                let transfer = state
                                    .snapshot
                                    .transfers
                                    .iter_mut()
                                    .find(|t| {
                                        t.id == id && t.peer_id == peer && t.direction == "send"
                                    })
                                    .context("Unexpected file acceptance")?;
                                match transfer.status.as_str() {
                                    "queued" => {
                                        transfer.status = "sending".into();
                                        false
                                    }
                                    "cancelled" | "failed" | "complete" => true,
                                    _ => bail!("Unexpected file acceptance"),
                                }
                            };
                            if terminal {
                                session
                                    .tx
                                    .send(Frame::Control(Control::Cancel { id }))
                                    .await?;
                            }
                        }
                        Frame::Chunk { id, data } => {
                            let id = id.to_string();
                            if self.transfer_status(&id) == "cancelled" {
                                incoming.remove(&id);
                                continue;
                            }
                            let file = incoming
                                .get_mut(&id)
                                .context("Chunk has no accepted file")?;
                            ensure!(
                                !data.is_empty()
                                    && data.len() <= protocol::CHUNK_SIZE
                                    && file.bytes + data.len() as u64 <= file.size,
                                "Invalid file chunk size"
                            );
                            file.file.write_all(&data).await?;
                            file.hasher.update(&data);
                            file.bytes += data.len() as u64;
                            self.update_transfer(&id, "receiving", Some(file.bytes), None);
                        }
                        Frame::Control(Control::FileEnd { id }) => {
                            if self.transfer_status(&id) == "cancelled" {
                                incoming.remove(&id);
                                continue;
                            }
                            let mut file =
                                incoming.remove(&id).context("Unexpected file completion")?;
                            let valid = file.bytes == file.size
                                && hex::encode(file.hasher.clone().finalize())
                                    == file.expected_hash;
                            let mut error = None;
                            let published = if valid {
                                file.file.flush().await?;
                                file.file.sync_all().await?;
                                let published = self.publish_incoming(peer, &id, &file)?;
                                if !published {
                                    error = Some(FILE_PERMISSION_DENIED.into());
                                }
                                published
                            } else {
                                self.update_transfer(
                                    &id,
                                    "failed",
                                    None,
                                    Some("File integrity check failed".into()),
                                );
                                error = Some("File integrity check failed".into());
                                false
                            };
                            session
                                .tx
                                .send(Frame::Control(Control::FileResult {
                                    id,
                                    ok: published,
                                    error,
                                }))
                                .await?;
                        }
                        Frame::Control(Control::FileResult { id, ok, error }) => {
                            let s = lock(&self.state);
                            let transfer = s
                                .snapshot
                                .transfers
                                .iter()
                                .find(|t| t.id == id && t.peer_id == peer && t.direction == "send")
                                .context("Unexpected file result")?;
                            ensure!(
                                match transfer.status.as_str() {
                                    "queued" => !ok,
                                    "sending" | "cancelled" | "failed" | "complete" => true,
                                    _ => false,
                                },
                                "Unexpected file result"
                            );
                            let terminal = ["cancelled", "failed", "complete"]
                                .contains(&transfer.status.as_str());
                            drop(s);
                            if terminal {
                                continue;
                            }
                            let error = error.map(|error| {
                                if error == FILE_PERMISSION_DENIED {
                                    FILE_PERMISSION_DENIED.into()
                                } else {
                                    "Receiving device could not verify or save the file".into()
                                }
                            });
                            self.update_transfer(
                                &id,
                                if ok { "complete" } else { "failed" },
                                None,
                                error,
                            );
                        }
                        Frame::Control(Control::Cancel { id }) => {
                            incoming.remove(&id);
                            if let Some(t) =
                                lock(&self.state).snapshot.transfers.iter_mut().find(|t| {
                                    t.id == id
                                        && t.peer_id == peer
                                        && ["hashing", "queued", "sending", "receiving"]
                                            .contains(&t.status.as_str())
                                })
                            {
                                t.status = "cancelled".into();
                            }
                        }
                        _ => bail!("Unexpected protocol message"),
                    }
                }
            }
        }
    }
    fn publish_incoming(&self, peer: &str, id: &str, file: &Incoming) -> Result<bool> {
        let mut state = lock(&self.state);
        let allowed = state
            .trusted
            .get(peer)
            .is_some_and(|p| p.permissions.receive_files);
        let active = state.snapshot.transfers.iter().any(|t| {
            t.id == id && t.peer_id == peer && t.direction == "receive" && t.status == "receiving"
        });
        if !allowed || !active {
            return Ok(false);
        }
        // The grant check and atomic publication share the permission-update lock.
        // No revocation can commit between this check and publication.
        let name = self.publish_file(&file.temp, &file.name)?;
        if let Some(t) = state.snapshot.transfers.iter_mut().find(|t| t.id == id) {
            t.status = "complete".into();
            t.transferred_bytes = file.bytes;
            t.file_name = name;
            t.error = None;
        }
        Ok(true)
    }
    fn publish_file(&self, temp: &Path, name: &str) -> Result<String> {
        // Publish atomically without replacing an existing file. Both locations
        // are in the same receive directory, as required by renameat2.
        let source = Path::new(name);
        let stem = source
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("file");
        let extension = source.extension().and_then(|s| s.to_str());
        for i in 0..1000 {
            let name = if i == 0 {
                name.to_string()
            } else {
                match extension {
                    Some(ext) => format!("{stem} ({i}).{ext}"),
                    None => format!("{stem} ({i})"),
                }
            };
            let path = self.config.receive_dir.join(&name);
            match publication::publish_no_clobber(temp, &path) {
                Ok(()) => {
                    return Ok(name);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).context("Publish received file"),
            }
        }
        bail!("Too many files with this name")
    }
    async fn send_file_async(
        &self,
        peer: &str,
        session: Arc<Session>,
        id: uuid::Uuid,
        path: &Path,
        manifest: (&str, u64),
        library: bool,
    ) -> Result<()> {
        let (name, size) = manifest;
        let id_text = id.to_string();
        let mut file = tokio::fs::File::open(path).await?;
        let mut hasher = Sha256::new();
        let mut buffer = vec![0; protocol::CHUNK_SIZE];
        loop {
            ensure!(
                self.transfer_status(&id_text) != "cancelled",
                "Transfer cancelled"
            );
            if library {
                self.library_download_allowed(peer, path)?;
            }
            let n = file.read(&mut buffer).await?;
            if n == 0 {
                break;
            }
            hasher.update(&buffer[..n]);
        }
        let hash = hex::encode(hasher.finalize());
        self.authorized_session(peer)?;
        if library {
            self.library_download_allowed(peer, path)?;
        }
        self.update_transfer(&id_text, "queued", None, None);
        session
            .tx
            .send(Frame::Control(Control::FileOffer {
                id: id_text.clone(),
                name: name.into(),
                size,
                sha256: hash,
            }))
            .await?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while self.transfer_status(&id_text) == "queued" {
            ensure!(
                tokio::time::Instant::now() < deadline,
                "Receiving device did not accept this file"
            );
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        ensure!(
            self.transfer_status(&id_text) == "sending",
            "Transfer stopped"
        );
        file = tokio::fs::File::open(path).await?;
        let mut sent = 0;
        loop {
            ensure!(
                self.transfer_status(&id_text) == "sending",
                "Transfer stopped"
            );
            self.authorized_session(peer)?;
            if library {
                self.library_download_allowed(peer, path)?;
            }
            let n = file.read(&mut buffer).await?;
            if n == 0 {
                break;
            }
            sent += n as u64;
            ensure!(sent <= size, "Selected file changed during transfer");
            session
                .tx
                .send(Frame::Chunk {
                    id,
                    data: buffer[..n].to_vec(),
                })
                .await?;
            self.update_transfer(&id_text, "sending", Some(sent), None);
        }
        ensure!(sent == size, "Selected file changed during transfer");
        session
            .tx
            .send(Frame::Control(Control::FileEnd {
                id: id_text.clone(),
            }))
            .await?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        while self.transfer_status(&id_text) == "sending" {
            ensure!(
                tokio::time::Instant::now() < deadline,
                "Receiving device did not confirm this file"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    }
    fn start_discovery(self: &Arc<Self>) {
        // A loopback-only listener is a diagnostic peer, never a LAN service.
        if self
            .config
            .bind_address
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
        {
            return;
        }
        let Ok(daemon) = mdns_sd::ServiceDaemon::new() else {
            return;
        };
        let local = self.snapshot().local_device;
        let properties = [
            ("id", local.id.as_str()),
            ("name", local.name.as_str()),
            ("platform", local.platform.as_str()),
            ("version", "2"),
        ];
        let Ok(service) = mdns_sd::ServiceInfo::new(
            SERVICE_TYPE,
            &format!("OneConnect-{}", &local.id[..12]),
            &format!("oneconnect-{}.local.", &local.id[..12]),
            "",
            local.port,
            &properties[..],
        ) else {
            let _ = daemon.shutdown();
            return;
        };
        if daemon.register(service.enable_addr_auto()).is_err() {
            let _ = daemon.shutdown();
            return;
        }
        let Ok(receiver) = daemon.browse(SERVICE_TYPE) else {
            let _ = daemon.shutdown();
            return;
        };
        lock(&self.state).snapshot.discovery_running = true;
        *lock(&self.mdns) = Some(daemon);
        let weak = Arc::downgrade(self);
        let task = self.runtime.spawn(async move {
            loop {
                let Ok(event) = receiver.recv_async().await else {
                    break;
                };
                let Some(e) = weak.upgrade() else {
                    break;
                };
                if e.stopped.load(Ordering::SeqCst) {
                    break;
                }
                if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
                    let Some(id) = info.get_property_val_str("id") else {
                        continue;
                    };
                    if id == e.identity.id || id.len() != 64 || hex::decode(id).is_err() {
                        continue;
                    }
                    let name = info.get_property_val_str("name").unwrap_or("Nearby device");
                    let platform = info.get_property_val_str("platform").unwrap_or("unknown");
                    if !valid_label(name) || !valid_label(platform) {
                        continue;
                    }
                    let Some(ip) = info
                        .get_addresses()
                        .iter()
                        .find(|ip| ip.is_ipv4())
                        .or_else(|| info.get_addresses().iter().next())
                    else {
                        continue;
                    };
                    let address = SocketAddr::new(ip.to_ip_addr(), info.get_port()).to_string();
                    let mut state = lock(&e.state);
                    if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == id) {
                        if !p.online {
                            p.address = address;
                            p.last_seen = now();
                        }
                    } else if state.snapshot.peers.len() < 256 {
                        state.snapshot.peers.push(Peer {
                            id: id.into(),
                            name: name.into(),
                            platform: platform.into(),
                            address,
                            paired: false,
                            online: false,
                            last_seen: now(),
                            permissions: PeerPermissions::default(),
                            battery: None,
                        });
                    }
                }
            }
        });
        self.track_task(task.abort_handle());
    }
    fn start_reconnect(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let in_flight = Arc::new(Mutex::new(HashSet::<String>::new()));
        let task = self.runtime.spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(5));
            interval.tick().await;
            loop {
                interval.tick().await;
                let Some(engine) = weak.upgrade() else {
                    break;
                };
                if engine.stopped.load(Ordering::SeqCst) {
                    break;
                }
                let candidates = {
                    let state = lock(&engine.state);
                    state
                        .snapshot
                        .peers
                        .iter()
                        .filter(|p| {
                            !p.online
                                && state.trusted.contains_key(&p.id)
                                && engine.identity.id < p.id
                        })
                        .filter_map(|p| {
                            p.address
                                .parse::<SocketAddr>()
                                .ok()
                                .map(|address| (p.id.clone(), address))
                        })
                        .collect::<Vec<_>>()
                };
                for (peer, address) in candidates {
                    {
                        let mut pending = lock(&in_flight);
                        if pending.len() >= 4 {
                            break;
                        }
                        if !pending.insert(peer.clone()) {
                            continue;
                        }
                    }
                    let e = engine.clone();
                    let pending = in_flight.clone();
                    let runtime = engine.runtime.clone();
                    let task = runtime.spawn(async move {
                        let _ = e.connect_async(address, Some(peer.clone())).await;
                        lock(&pending).remove(&peer);
                    });
                    engine.track_task(task.abort_handle());
                }
            }
        });
        self.track_task(task.abort_handle());
    }
}
