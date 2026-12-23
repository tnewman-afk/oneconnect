// SPDX-License-Identifier: GPL-3.0-only
//! OneConnect's local device engine. Unknown TLS identities can only pair.
mod actions;
mod bluetooth;
pub use bluetooth::{BLUETOOTH_FILE_LIMIT, BLUETOOTH_UUID};
#[cfg(test)]
mod battery_tests;
#[cfg(test)]
mod connect_tests;
pub mod events;
mod history;
#[cfg(test)]
mod history_tests;
mod invitation;
pub use actions::{openable, ACTIONS};
#[cfg(any(target_os = "linux", test))]
mod keyring;
mod library;
mod media;
mod models;
mod offers;
#[cfg(test)]
mod offers_tests;
pub use invitation::PairingInvitation;
mod channel;
mod folders;
mod groups;
mod guest;
pub use groups::{GroupSend, MY_DEVICES};
#[cfg(test)]
mod folders_tests;
#[cfg(test)]
mod groups_tests;
#[cfg(test)]
mod guest_tests;
#[cfg(test)]
mod permissions_tests;
#[cfg(test)]
mod profile_tests;
mod protocol;
mod publication;
mod resume;
#[cfg(test)]
mod resume_tests;
pub mod security;
#[cfg(test)]
mod security_tests;
mod sends;
pub use channel::{ChannelMessage, CHANNELS};
mod status;
mod sync;
#[cfg(test)]
mod sync_tests;
pub use events::{EngineEvent, EventBatch};
pub use history::{DEFAULT_RETENTION_DAYS, RETENTION_CHOICES};
pub use models::*;
pub use protocol::validate_file_name;
/// A received file's path inside the receive folder: `/`-separated segments,
/// each a valid file name, as folders.rs places them.
pub fn validate_received_path(path: &str) -> Result<()> {
    folders::segments(path).map(|_| ())
}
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
/// UDP broadcast beacon, the fallback when multicast discovery is blocked.
const BEACON_PORT: u16 = DEFAULT_PORT;
const HISTORY_LIMIT: usize = 200;
const HISTORY_SAVE_DELAY: Duration = Duration::from_secs(1);
const FILE_PERMISSION_DENIED: &str = "File sharing is blocked on the receiving device";
const BATTERY_HEARTBEAT: Duration = Duration::from_secs(30);
const BATTERY_UPDATE_INTERVAL: Duration = Duration::from_secs(2);
const BATTERY_FRESHNESS: Duration = Duration::from_secs(120);
const LOCAL_BATTERY_FRESHNESS: Duration = Duration::from_secs(90);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
const PAIRING_TIMEOUT: Duration = Duration::from_secs(120);
/// How long an ended session may take to deliver its last word.
const LAST_WORD_TIMEOUT: Duration = Duration::from_secs(1);
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
trait Lockable {
    type Guard<'a>
    where
        Self: 'a;
    fn lock_guard(&self) -> Self::Guard<'_>;
}
impl<T> Lockable for Mutex<T> {
    type Guard<'a>
        = std::sync::MutexGuard<'a, T>
    where
        T: 'a;
    fn lock_guard(&self) -> Self::Guard<'_> {
        self.lock().unwrap_or_else(|p| p.into_inner())
    }
}
impl<L: Lockable> Lockable for Arc<L> {
    type Guard<'a>
        = L::Guard<'a>
    where
        L: 'a;
    fn lock_guard(&self) -> Self::Guard<'_> {
        (**self).lock_guard()
    }
}
fn lock<L: Lockable>(m: &L) -> L::Guard<'_> {
    m.lock_guard()
}

/// Engine state behind one lock. Any mutable access marks the state changed;
/// releasing the lock then advances the revision and wakes subscribers, so a
/// subscriber can never miss a change between its snapshot and its wait.
struct StateLock {
    inner: Mutex<State>,
    changes: tokio::sync::watch::Sender<u64>,
}
impl State {
    /// Whether this session is one of the device's links: the one in use, or the
    /// one standing by. The two devices never notice a lost link at the same
    /// moment, so one may already be talking on the link the other still holds
    /// in reserve. Anything else is a replaced session.
    fn carries(&self, peer: &str, session: &Session) -> bool {
        [self.sessions.get(peer), self.standby.get(peer)]
            .into_iter()
            .flatten()
            .any(|link| link.id == session.id)
    }
}
impl StateLock {
    fn new(state: State) -> Self {
        let (changes, _) = tokio::sync::watch::channel(state.revision);
        Self {
            inner: Mutex::new(state),
            changes,
        }
    }
}
impl Lockable for StateLock {
    type Guard<'a> = StateGuard<'a>;
    fn lock_guard(&self) -> StateGuard<'_> {
        StateGuard {
            guard: self.inner.lock().unwrap_or_else(|p| p.into_inner()),
            changes: &self.changes,
            touched: false,
        }
    }
}
struct StateGuard<'a> {
    guard: std::sync::MutexGuard<'a, State>,
    changes: &'a tokio::sync::watch::Sender<u64>,
    touched: bool,
}
impl StateGuard<'_> {
    /// Bookkeeping that no subscriber needs to see, such as a last-seen tick.
    fn quiet(&mut self) -> &mut State {
        &mut self.guard
    }
    fn touch(&mut self) {
        self.touched = true;
    }
    /// Publish now, so the revision read under this lock matches the state.
    fn commit(&mut self) {
        if std::mem::take(&mut self.touched) {
            self.guard.revision += 1;
            self.changes.send_replace(self.guard.revision);
        }
    }
}
impl std::ops::Deref for StateGuard<'_> {
    type Target = State;
    fn deref(&self) -> &State {
        &self.guard
    }
}
impl std::ops::DerefMut for StateGuard<'_> {
    fn deref_mut(&mut self) -> &mut State {
        self.touched = true;
        &mut self.guard
    }
}
impl Drop for StateGuard<'_> {
    fn drop(&mut self) {
        self.commit();
    }
}
fn valid_label(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 80 && !s.chars().any(char::is_control)
}
pub const MAX_NAME_CHARS: usize = 64;
pub const NAME_RULE: &str = "Use a device name between 1 and 64 characters";
/// One name rule for the engine, the desktop UI and the Android UI: trimmed,
/// 1–64 Unicode characters (code points, which every platform counts the
/// same way), no control characters.
fn valid_name(s: &str) -> bool {
    s == s.trim()
        && (1..=MAX_NAME_CHARS).contains(&s.chars().count())
        && !s.chars().any(char::is_control)
}
/// Trim a device name and check it against the shared name rule.
pub fn validate_device_name(name: &str) -> Result<String> {
    let name = name.trim();
    ensure!(valid_name(name), NAME_RULE);
    Ok(name.to_owned())
}
/// How a session reaches its peer, for the status line.
/// How a session's bytes travel. Only IP links teach the engine an address
/// to dial again; every link carries the same TLS and pinned identity.
#[derive(Debug, Clone, Copy)]
enum Link {
    Ip(SocketAddr),
    /// Dialed on our own to reach a paired device again (sync.rs).
    Redial(SocketAddr),
    /// An RFCOMM stream the platform opened (bluetooth.rs).
    Bluetooth(Option<uuid::Uuid>),
    /// An in-process byte stream, standing in for non-IP transports in tests.
    #[cfg(test)]
    Memory,
}
impl Link {
    fn address(self) -> Option<SocketAddr> {
        match self {
            Link::Ip(address) | Link::Redial(address) => Some(address),
            Link::Bluetooth(_) => None,
            #[cfg(test)]
            Link::Memory => None,
        }
    }
    fn via(self) -> &'static str {
        match self {
            Link::Ip(address) | Link::Redial(address) => path_name(address.ip()),
            Link::Bluetooth(_) => "bluetooth",
            #[cfg(test)]
            Link::Memory => "memory",
        }
    }
    /// Nobody asked for this dial, so it may never bring up a pairing prompt.
    fn unattended(self) -> bool {
        matches!(self, Link::Redial(_) | Link::Bluetooth(None))
    }
}
/// The byte stream under a session's TLS: TCP today, any reliable stream later.
/// Any reliable byte stream a session can run over (TCP, Bluetooth, a test pipe).
pub trait SessionIo: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static {}
impl<T: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static> SessionIo for T {}
fn path_name(ip: std::net::IpAddr) -> &'static str {
    match ip {
        // Tailscale assigns addresses from the CGNAT range 100.64.0.0/10.
        std::net::IpAddr::V4(v4)
            if v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]) =>
        {
            "tailscale"
        }
        std::net::IpAddr::V6(v6) if v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0] => "tailscale",
        _ => "lan",
    }
}
fn valid_device_type(s: &str) -> bool {
    DEVICE_TYPES.contains(&s)
}
fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
/// PC to PC: offline after three missed pings (15 s). A phone's network is
/// suspended when idle, so faster pings would only cause reconnect churn.
fn liveness_interval(local: &str, peer: &str) -> Duration {
    if ["phone", "tablet"].contains(&local) || ["phone", "tablet"].contains(&peer) {
        Duration::from_secs(15)
    } else {
        Duration::from_secs(5)
    }
}
/// A phone leaves proving the link to the computer it is connected to, whose
/// pings it answers anyway. It still sends every fourth of its own, to know the
/// response time, and all of them once the computer goes quiet.
const QUIET_PINGS: u32 = 3;
fn answers_only(local: &str, peer: &str) -> bool {
    let mobile = |kind: &str| ["phone", "tablet"].contains(&kind);
    mobile(local) && !mobile(peer)
}
/// Feature ids exchanged in grants, one per local permission switch.
const GRANT_FEATURES: [&str; 15] = [
    "open",
    "files",
    "text",
    "battery",
    "clipboard",
    "library",
    "media",
    "ring",
    "lock",
    "awake",
    "status",
    "notifications",
    "input",
    "commands",
    "photos",
];
fn granted(permissions: &PeerPermissions) -> Vec<String> {
    [
        ("files", permissions.receive_files),
        ("text", permissions.receive_text),
        ("battery", permissions.share_battery),
        ("clipboard", permissions.sync_clipboard),
        ("library", permissions.share_library),
        ("media", permissions.share_media),
        ("ring", permissions.ring_device),
        ("lock", permissions.lock_device),
        ("awake", permissions.keep_awake),
        ("open", permissions.open_links),
        ("status", permissions.share_status),
        ("notifications", permissions.share_notifications),
        ("input", permissions.remote_input),
        ("commands", permissions.run_commands),
        ("photos", permissions.share_photos),
    ]
    .into_iter()
    .filter(|(_, allowed)| *allowed)
    .map(|(feature, _)| feature.to_owned())
    .collect()
}
const PROFILE_BURST: usize = 20;
const PROFILE_WINDOW: Duration = Duration::from_secs(10);
const TRUST_SAVE_DELAY: Duration = Duration::from_millis(500);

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
    ended: AtomicBool,
    incoming_changed: tokio::sync::Notify,
    // Notify coalesces provider events without retaining battery values in the
    // transfer queue. The writer reads the current persisted grant at dispatch.
    battery_changed: tokio::sync::Notify,
    /// The side that dialed. Duplicate sessions keep the lower identity's dial.
    dialed_locally: bool,
    /// Ping cadence; three silent intervals end the session.
    interval: Duration,
    pings: Mutex<HashMap<u64, Instant>>,
    ping_now: tokio::sync::Notify,
    /// See `answers_only`; and when the device last sent anything.
    answers_only: AtomicBool,
    heard: Mutex<Instant>,
    /// Set by a goodbye, so the device can show why it went away.
    bye_reason: Mutex<Option<String>>,
    /// Our own goodbye reached the socket, or nothing more will be written.
    bye_written: AtomicBool,
    /// The person ended this session: only this is still written, then it closes.
    last_word: Mutex<Option<Control>>,
    closing: tokio::sync::Notify,
    /// The reader ended: the other device closed its side, or this one stopped reading.
    reader_done: AtomicBool,
    /// A device that isn't paired sending files here (guest.rs).
    guest: AtomicBool,
    /// Over Bluetooth; a Wi‑Fi session for the same device is always kept instead.
    bluetooth: AtomicBool,
}
impl Session {
    fn new(
        id: String,
        pairing_deadline: Instant,
        tx: mpsc::Sender<Frame>,
        dialed_locally: bool,
        interval: Duration,
    ) -> Self {
        Self {
            id,
            pairing_deadline,
            tx,
            authorized: AtomicBool::new(false),
            local_approved: AtomicBool::new(false),
            remote_approved: AtomicBool::new(false),
            abort: Mutex::new(vec![]),
            ended: AtomicBool::new(false),
            incoming_changed: tokio::sync::Notify::new(),
            battery_changed: tokio::sync::Notify::new(),
            dialed_locally,
            interval,
            pings: Mutex::new(HashMap::new()),
            ping_now: tokio::sync::Notify::new(),
            answers_only: AtomicBool::new(false),
            heard: Mutex::new(Instant::now()),
            bye_reason: Mutex::new(None),
            bye_written: AtomicBool::new(false),
            last_word: Mutex::new(None),
            closing: tokio::sync::Notify::new(),
            reader_done: AtomicBool::new(false),
            guest: AtomicBool::new(false),
            bluetooth: AtomicBool::new(false),
        }
    }
    /// Stops everything the session runs. It is listed a moment before its tasks
    /// exist, so run_session looks at `ended` once it has started them.
    fn end(&self) {
        self.ended.store(true, Ordering::SeqCst);
        for handle in lock(&self.abort).drain(..) {
            handle.abort();
        }
    }
    fn is_closing(&self) -> bool {
        lock(&self.last_word).is_some()
    }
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
        self.session.end();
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
    /// The third value reports whether a visible reading expired.
    fn prepare(
        &mut self,
        state: &mut State,
        peer: &str,
        session: &Session,
        instant: Instant,
    ) -> (Option<Frame>, Duration, bool) {
        let expired = Engine::expire_batteries(state, instant);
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
            return (None, next_heartbeat, expired);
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
            return (None, next_heartbeat, expired);
        }
        let elapsed = self
            .sent_at
            .map(|sent| instant.saturating_duration_since(sent));
        let changed = self.previous != Some(status);
        if !changed {
            if status.is_none() {
                return (None, next_heartbeat, expired);
            }
            if let Some(elapsed) = elapsed.filter(|v| *v < BATTERY_HEARTBEAT) {
                return (
                    None,
                    (BATTERY_HEARTBEAT - elapsed).min(freshness_wait),
                    expired,
                );
            }
        } else if status.is_some() && self.previous.is_some() {
            if let Some(elapsed) = elapsed.filter(|v| *v < BATTERY_UPDATE_INTERVAL) {
                return (
                    None,
                    (BATTERY_UPDATE_INTERVAL - elapsed).min(freshness_wait),
                    expired,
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
            expired,
        )
    }
}
struct State {
    invitation: Option<invitation::InvitationRecord>,
    snapshot: Snapshot,
    trusted: BTreeMap<String, Peer>,
    sessions: HashMap<String, Arc<Session>>,
    /// A Bluetooth session kept beside a device's Wi‑Fi session (bluetooth.rs);
    /// it takes over at once if the Wi‑Fi one ends.
    standby: HashMap<String, Arc<Session>>,
    battery_received: HashMap<String, Instant>,
    local_battery_received: Option<Instant>,
    local_media: Option<MediaStatus>,
    local_status: Option<PhoneStatus>,
    /// What this device shares over channels, and requests waiting for the platform.
    local_channels: BTreeMap<(String, String), serde_json::Value>,
    channel_inbox: Vec<ChannelMessage>,
    media_commands: Vec<MediaCommand>,
    /// Devices that asked to lock this computer, and links to open; see actions.rs.
    lock_requests: Vec<String>,
    /// Features the platform turned on while running (set_optional_features).
    optional_features: Vec<String>,
    open_requests: Vec<(String, String)>,
    /// Monotonic across restarts: receivers ignore an older profile.
    profile_revision: u64,
    /// Advances on every visible change; see StateLock.
    revision: u64,
    /// Outgoing grants revision, and the newest received from each device.
    grants_revision: u64,
    peer_grants_revision: HashMap<String, u64>,
    /// When each device last asked for each feature, for rate limiting.
    grant_requested: HashMap<(String, String), Instant>,
    /// Offers waiting for Accept or Decline, and accepted ones not yet started.
    pending_offers: HashMap<String, offers::PendingOffer>,
    accepted_offers: HashMap<String, offers::PendingOffer>,
    /// Where an accepted send starts, when the receiver kept part of it.
    resume_from: HashMap<String, u64>,
    folders_in: HashMap<String, folders::FolderIn>,
    /// While devices that aren't paired may send here (guest.rs).
    guest_until: Option<Instant>,
    /// Sends kept across restarts; see sends.rs.
    sends: Vec<sends::PendingSend>,
    /// Text for offline devices, sent when they connect.
    outbox: Vec<offers::Queued>,
}
pub struct Engine {
    config: EngineConfig,
    identity: Identity,
    state: StateLock,
    runtime: Arc<EngineRuntime>,
    tasks: Mutex<Vec<AbortHandle>>,
    stopped: AtomicBool,
    /// Keep Bluetooth connected beside Wi‑Fi so it can take over at once (on by default).
    dual_links: AtomicBool,
    mdns: Mutex<Option<mdns_sd::ServiceDaemon>>,
    // Shared with background tasks, which hold only a weak engine reference.
    reconnect_now: Arc<tokio::sync::Notify>,
    /// Look at who is offline again, keeping each device's backoff.
    reconnect_check: Arc<tokio::sync::Notify>,
    beacon_now: Arc<tokio::sync::Notify>,
    media_commands_ready: Arc<tokio::sync::Notify>,
    actions_ready: Arc<tokio::sync::Notify>,
    channel_ready: Arc<tokio::sync::Notify>,
    trust_changed: Arc<tokio::sync::Notify>,
    trust_dirty: AtomicBool,
    /// What was last written to the Activity history file.
    history_saved: Mutex<history::Stored>,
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
    fn start_identity(mut config: EngineConfig, identity: Identity) -> Result<Arc<Self>> {
        config.name = validate_device_name(&config.name)?;
        ensure!(valid_label(&config.platform), "Invalid platform name");
        ensure!(
            valid_device_type(&config.device_type),
            "Invalid device type"
        );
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
        let listener = runtime.block_on(Self::bind_listener(&config))?;
        let port = listener.local_addr()?.port();
        if config.port != 0 {
            // A failed write only costs the preference; the bound port still works.
            let _ = security::atomic_write(
                &config.storage_dir.join("port.txt"),
                port.to_string().as_bytes(),
            );
        }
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
        let stored_history = history::load(&config.storage_dir, &identity.key, now());
        let retention = history::read_retention(&config.storage_dir);
        let stored_name = std::fs::read_to_string(config.storage_dir.join("name.txt"))
            .ok()
            .filter(|v| valid_name(v))
            .unwrap_or_else(|| config.name.clone());
        let snapshot = Snapshot {
            invitation_match: None,
            local_device: LocalDevice {
                id: identity.id.clone(),
                name: stored_name,
                platform: config.platform.clone(),
                device_type: config.device_type.clone(),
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
            transfers: stored_history.transfers.clone(),
            messages: stored_history.messages.clone(),
            discovery_running: false,
            receive_directory: config.receive_dir.display().to_string(),
            local_battery: None,
            actions: vec![],
            statuses: vec![],
            channels: vec![],
            shared_items: vec![],
            libraries: vec![],
            media: vec![],
            grant_requests: vec![],
            history_retention_days: retention,
            file_offers: vec![],
            groups: vec![],
            guest_until: None,
        };
        let engine = Arc::new(Self {
            config,
            identity,
            state: StateLock::new(State {
                invitation: None,
                snapshot,
                trusted,
                sessions: HashMap::new(),
                standby: HashMap::new(),
                battery_received: HashMap::new(),
                local_battery_received: None,
                local_media: None,
                local_status: None,
                local_channels: BTreeMap::new(),
                channel_inbox: vec![],
                media_commands: vec![],
                lock_requests: vec![],
                optional_features: vec![],
                open_requests: vec![],
                profile_revision: now_millis(),
                revision: 0,
                grants_revision: now_millis(),
                peer_grants_revision: HashMap::new(),
                grant_requested: HashMap::new(),
                pending_offers: HashMap::new(),
                accepted_offers: HashMap::new(),
                resume_from: HashMap::new(),
                folders_in: HashMap::new(),
                guest_until: None,
                sends: vec![],
                outbox: vec![],
            }),
            runtime,
            tasks: Mutex::new(vec![]),
            stopped: AtomicBool::new(false),
            dual_links: AtomicBool::new(true),
            mdns: Mutex::new(None),
            reconnect_now: Arc::new(tokio::sync::Notify::new()),
            reconnect_check: Arc::new(tokio::sync::Notify::new()),
            beacon_now: Arc::new(tokio::sync::Notify::new()),
            media_commands_ready: Arc::new(tokio::sync::Notify::new()),
            actions_ready: Arc::new(tokio::sync::Notify::new()),
            channel_ready: Arc::new(tokio::sync::Notify::new()),
            trust_changed: Arc::new(tokio::sync::Notify::new()),
            trust_dirty: AtomicBool::new(false),
            history_saved: Mutex::new(stored_history),
        });
        lock(&engine.state).snapshot.shared_items = engine.read_shared_items()?;
        engine.load_outbox(&mut lock(&engine.state));
        let groups = engine.load_groups();
        lock(&engine.state).snapshot.groups = groups;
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
                            .run_session(TlsStream::Server(stream), Link::Ip(address), None, None)
                            .await;
                    }
                });
                if let Some(e) = weak.upgrade() {
                    e.track_task(task.abort_handle());
                }
            }
        });
        engine.track_task(handle.abort_handle());
        engine.start_trust_writer();
        engine.start_history_writer();
        engine.start_discovery();
        engine.start_beacon();
        engine.start_reconnect();
        engine.start_housekeeping();
        engine.resume_sends();
        Ok(engine)
    }
    /// Port 0 binds any free port. Otherwise prefer the saved port inside the
    /// configured range, then each port of the range in order.
    async fn bind_listener(config: &EngineConfig) -> Result<TcpListener> {
        if config.port == 0 {
            return Ok(TcpListener::bind(format!("{}:0", config.bind_address)).await?);
        }
        let attempts = config.port_attempts.max(1);
        let range: Vec<u16> = (0..attempts)
            .filter_map(|offset| config.port.checked_add(offset))
            .collect();
        let saved = std::fs::read_to_string(config.storage_dir.join("port.txt"))
            .ok()
            .and_then(|v| v.trim().parse::<u16>().ok())
            .filter(|port| range.contains(port));
        let mut last_error = None;
        for port in saved.into_iter().chain(range.iter().copied()) {
            match TcpListener::bind(format!("{}:{port}", config.bind_address)).await {
                Ok(listener) => return Ok(listener),
                Err(error) => last_error = Some(error),
            }
        }
        Err(last_error
            .map(anyhow::Error::from)
            .unwrap_or_else(|| anyhow::anyhow!("No listening port is available"))
            .context(format!(
                "Ports {}–{} are in use by other software",
                config.port,
                range.last().copied().unwrap_or(config.port)
            )))
    }
    /// Profile and presence changes are saved off the hot path: debounced,
    /// written atomically, and flushed when the engine stops.
    fn mark_trust_dirty(&self) {
        self.trust_dirty.store(true, Ordering::SeqCst);
        self.trust_changed.notify_one();
    }
    fn flush_trust(&self) {
        if self.trust_dirty.swap(false, Ordering::SeqCst) {
            let state = lock(&self.state);
            if self.save_trust(&state).is_err() {
                self.trust_dirty.store(true, Ordering::SeqCst);
            }
        }
    }
    fn start_trust_writer(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let changed = self.trust_changed.clone();
        let task = self.runtime.spawn(async move {
            loop {
                changed.notified().await;
                tokio::time::sleep(TRUST_SAVE_DELAY).await;
                let Some(engine) = weak.upgrade() else { break };
                engine.flush_trust();
            }
        });
        self.track_task(task.abort_handle());
    }
    /// Activity is saved when state changes, after a short pause, and only
    /// when the part worth keeping actually changed. Nothing wakes while idle.
    fn flush_history(&self) {
        let (stored, retention) = {
            let state = lock(&self.state);
            let retention = state.snapshot.history_retention_days;
            (
                history::select(&state.snapshot, retention, now()),
                retention,
            )
        };
        let mut saved = lock(&self.history_saved);
        if retention == 0 || *saved == stored {
            return;
        }
        if history::save(&self.config.storage_dir, &self.identity.key, &stored).is_ok() {
            *saved = stored;
        }
    }
    fn start_history_writer(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let mut changes = self.state.changes.subscribe();
        let task = self.runtime.spawn(async move {
            while changes.changed().await.is_ok() {
                tokio::time::sleep(HISTORY_SAVE_DELAY).await;
                changes.mark_unchanged();
                let Some(engine) = weak.upgrade() else { break };
                engine.flush_history();
            }
        });
        self.track_task(task.abort_handle());
    }
    /// Until restart (0), 7 or 30 days. "Until restart" deletes what was stored.
    pub fn set_history_retention(&self, days: u32) -> Result<()> {
        history::write_retention(&self.config.storage_dir, days)?;
        if days == 0 {
            history::clear(&self.config.storage_dir)?;
            *lock(&self.history_saved) = history::Stored::default();
        }
        let mut state = lock(&self.state);
        state.snapshot.history_retention_days = days;
        state.touch();
        drop(state);
        self.flush_history();
        Ok(())
    }
    /// Removes finished items from Activity on this device, and the stored copy.
    pub fn clear_history(&self) -> Result<()> {
        let mut state = lock(&self.state);
        state.snapshot.messages.clear();
        state
            .snapshot
            .transfers
            .retain(|t| !["complete", "failed", "cancelled"].contains(&t.status.as_str()));
        state.touch();
        drop(state);
        history::clear(&self.config.storage_dir)?;
        *lock(&self.history_saved) = history::Stored::default();
        Ok(())
    }
    fn local_profile(&self) -> Control {
        let state = lock(&self.state);
        Control::Profile {
            name: state.snapshot.local_device.name.clone(),
            device_type: state.snapshot.local_device.device_type.clone(),
            revision: state.profile_revision,
        }
    }
    fn announce(&self) -> Result<()> {
        if let Some(daemon) = lock(&self.mdns).as_ref() {
            daemon.register(self.service_info()?.enable_addr_auto())?;
        }
        Ok(())
    }
    fn service_info(&self) -> Result<mdns_sd::ServiceInfo> {
        let local = lock(&self.state).snapshot.local_device.clone();
        let properties = [
            ("id", local.id.as_str()),
            ("name", local.name.as_str()),
            ("platform", local.platform.as_str()),
            ("type", local.device_type.as_str()),
            ("version", "2"),
        ];
        Ok(mdns_sd::ServiceInfo::new(
            SERVICE_TYPE,
            &format!("OneConnect-{}", &local.id[..12]),
            &format!("oneconnect-{}.local.", &local.id[..12]),
            "",
            local.port,
            &properties[..],
        )?)
    }
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_with_revision().1
    }
    /// The snapshot and the revision it reflects, read under one lock.
    pub fn snapshot_with_revision(&self) -> (u64, Snapshot) {
        let mut state = lock(&self.state);
        Self::expire(&mut state);
        (state.revision, state.snapshot.clone())
    }
    /// Drop readings that are too old to show, notifying only on a change.
    fn expire(state: &mut StateGuard<'_>) {
        let quiet = state.quiet();
        let mut changed = Self::expire_batteries(quiet, Instant::now());
        let before = quiet.snapshot.media.len();
        quiet
            .snapshot
            .media
            .retain(|m| now().saturating_sub(m.updated_at) <= 10);
        changed |= quiet.snapshot.media.len() != before;
        if changed {
            state.touch();
            state.commit();
        }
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
        if Self::record_local_battery(state.quiet(), status, Instant::now()) {
            state.touch();
        }
        Ok(())
    }
    /// Returns whether the visible reading changed.
    fn record_local_battery(
        state: &mut State,
        status: Option<BatteryStatus>,
        instant: Instant,
    ) -> bool {
        // A valid unchanged provider read is still evidence of freshness. Only
        // status changes wake writers; their heartbeat refreshes stable values.
        state.local_battery_received = status.map(|_| instant);
        if state.snapshot.local_battery != status {
            state.snapshot.local_battery = status;
            for session in state.sessions.values() {
                session.battery_changed.notify_one();
            }
            return true;
        }
        false
    }
    /// Returns whether any visible reading expired.
    fn expire_batteries(state: &mut State, instant: Instant) -> bool {
        let mut changed = false;
        if state.snapshot.local_battery.is_none() {
            state.local_battery_received = None;
        } else if !state.local_battery_received.is_some_and(|received| {
            instant.saturating_duration_since(received) < LOCAL_BATTERY_FRESHNESS
        }) {
            changed |= Self::record_local_battery(state, None, instant);
        }
        state.battery_received.retain(|peer, received| {
            let fresh = instant.saturating_duration_since(*received) < BATTERY_FRESHNESS;
            if !fresh {
                if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == *peer) {
                    changed |= p.battery.take().is_some();
                }
            }
            fresh
        });
        changed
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
        self.register_connection(stream, Link::Ip(address), deadline, None)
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
        link: Link,
        deadline: tokio::time::Instant,
        invitation: Option<invitation::InvitationClaim>,
    ) -> Result<ConnectReceipt> {
        let (ready, receipt) = oneshot::channel();
        let task = self.runtime.spawn({
            let e = self.clone();
            async move {
                e.run_session(TlsStream::Client(stream), link, Some(ready), invitation)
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
            *lock(&session.last_word) = Some(Control::PairReject {
                session: session.id.clone(),
            });
            Self::invalidate_pairing(&mut s, &r.peer_id, &session);
            session
        };
        self.close_after_last_word(&session);
        Ok(())
    }
    pub fn unpair(&self, peer: &str) -> Result<()> {
        let (session, persisted) = {
            let mut s = lock(&self.state);
            if let Some(standby) = s.standby.remove(peer) {
                standby.end();
            }
            let session = s.sessions.get(peer).cloned();
            if let Some(session) = &session {
                *lock(&session.last_word) = Some(Control::Unpair);
                Self::invalidate_pairing(&mut s, peer, session);
            }
            (session, self.drop_trust(&mut s, peer))
        };
        self.remove_partials(Some(peer));
        self.leave_groups(peer);
        if let Some(session) = session {
            self.close_after_last_word(&session);
        }
        persisted
    }
    /// The pairing is over, whichever side ended it.
    fn drop_trust(&self, state: &mut State, peer: &str) -> Result<()> {
        state.trusted.remove(peer);
        self.discard_queued_for(state, peer);
        if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == peer) {
            p.paired = false;
            p.battery = None;
            p.permissions.reset_consent();
        }
        state.snapshot.statuses.retain(|m| m.peer_id != peer);
        state.snapshot.channels.retain(|m| m.peer_id != peer);
        state.battery_received.remove(peer);
        self.save_trust(state)
    }
    /// The session is gone for this device at once. Its connection stays just
    /// long enough for `last_word` to be read: closing right after queueing it
    /// lost it, so the other device went on believing it was paired.
    fn close_after_last_word(&self, session: &Arc<Session>) {
        session.closing.notify_one();
        session.incoming_changed.notify_one();
        let closing = session.clone();
        self.runtime.spawn(async move {
            let deadline = Instant::now() + LAST_WORD_TIMEOUT;
            while Instant::now() < deadline && !closing.reader_done.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            closing.end();
        });
        self.disconnect_session(&session.id);
    }
    /// A new pairing must not inherit the previous pairing's unfinished work.
    fn discard_queued_for(&self, state: &mut State, peer: &str) {
        state.outbox.retain(|item| item.peer != peer);
        for message in &mut state.snapshot.messages {
            if message.peer_id == peer && message.delivery.as_deref() == Some("queued") {
                message.delivery = Some("expired".into());
            }
        }
        self.save_outbox(&state.outbox);
        self.forget_sends_to(state, peer);
        Self::clear_offers(state, peer);
        state.folders_in.retain(|_, folder| folder.peer != peer);
        if let Some(standby) = state.standby.remove(peer) {
            standby.authorized.store(false, Ordering::SeqCst);
            standby.end();
        }
    }
    /// Persist before applying a grant. A failed write leaves the old grant and
    /// active transfers unchanged; callers receive an error and may retry.
    pub fn set_permission(&self, peer: &str, permission: &str, value: &str) -> Result<()> {
        ensure!(
            GRANT_FEATURES.contains(&permission)
                || [
                    "proximity",
                    "calls",
                    "screenshots",
                    "batteryAlert",
                    "followFocus",
                    "notesWhenActive"
                ]
                .contains(&permission),
            "Unknown sharing permission"
        );
        let allowed = match value {
            "allow" => true,
            "block" => false,
            "ask" if permission == "files" => true,
            _ => bail!("Permission value must be allow or block"),
        };
        let ask = value == "ask";
        let (session, cancelled) = {
            let mut state = lock(&self.state);
            let mut trusted = state.trusted.clone();
            let paired = trusted
                .get_mut(peer)
                .filter(|p| p.paired)
                .context("Pair this device before changing its sharing permissions")?;
            match permission {
                "files" => {
                    paired.permissions.receive_files = allowed;
                    paired.permissions.ask_files = ask;
                }
                "text" => paired.permissions.receive_text = allowed,
                "battery" => paired.permissions.share_battery = allowed,
                "clipboard" => paired.permissions.sync_clipboard = allowed,
                "library" => paired.permissions.share_library = allowed,
                "media" => paired.permissions.share_media = allowed,
                "ring" => paired.permissions.ring_device = allowed,
                "lock" => paired.permissions.lock_device = allowed,
                "awake" => paired.permissions.keep_awake = allowed,
                "open" => paired.permissions.open_links = allowed,
                "status" => paired.permissions.share_status = allowed,
                "proximity" => paired.permissions.lock_when_away = allowed,
                "calls" => paired.permissions.pause_for_calls = allowed,
                "screenshots" => paired.permissions.send_screenshots = allowed,
                "batteryAlert" => paired.permissions.alert_low_battery = allowed,
                "followFocus" => paired.permissions.follow_focus = allowed,
                "notesWhenActive" => paired.permissions.notes_when_active = allowed,
                "notifications" => paired.permissions.share_notifications = allowed,
                "input" => paired.permissions.remote_input = allowed,
                "commands" => paired.permissions.run_commands = allowed,
                "photos" => paired.permissions.share_photos = allowed,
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
                cancelled.extend(
                    state
                        .snapshot
                        .file_offers
                        .iter()
                        .filter(|o| o.peer_id == peer)
                        .map(|o| o.id.clone()),
                );
                Self::clear_offers(&mut state, peer);
                state.folders_in.retain(|_, folder| folder.peer != peer);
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
        if allowed {
            let feature = permission.to_owned();
            lock(&self.state)
                .snapshot
                .grant_requests
                .retain(|r| !(r.peer_id == peer && r.feature == feature));
        }
        if let Some(session) = &session {
            self.send_grants(peer, session);
        }
        if !allowed && ACTIONS.contains(&permission) {
            self.end_actions(peer, permission);
        }
        if let Some(session) = session {
            if permission == "media" && !allowed {
                let _ = session
                    .tx
                    .try_send(Frame::Control(Control::Media { status: None }));
            }
            if permission == "battery" {
                session.battery_changed.notify_one();
            }
            if permission == "status" {
                self.send_status(peer, &session);
            }
            if allowed && channel::CHANNELS.iter().any(|(_, g)| *g == permission) {
                self.send_channel_state(peer, &session);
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
    /// Save the new name, then announce it on every open connection at once.
    /// Receivers persist it, so it also survives their restarts.
    pub fn rename_local(&self, name: &str) -> Result<()> {
        ensure!(
            !self.stopped.load(Ordering::SeqCst),
            "OneConnect is stopped"
        );
        let name = validate_device_name(name)?;
        security::atomic_write(&self.config.storage_dir.join("name.txt"), name.as_bytes())?;
        let (profile, senders) = {
            let mut state = lock(&self.state);
            if state.snapshot.local_device.name == name {
                return Ok(());
            }
            state.snapshot.local_device.name = name;
            state.profile_revision = (state.profile_revision + 1).max(now_millis());
            let senders: Vec<_> = state.sessions.values().map(|s| s.tx.clone()).collect();
            let local = &state.snapshot.local_device;
            (
                (
                    local.name.clone(),
                    local.device_type.clone(),
                    state.profile_revision,
                ),
                senders,
            )
        };
        for sender in senders {
            let (name, device_type, revision) = profile.clone();
            let frame = Frame::Control(Control::Profile {
                name,
                device_type,
                revision,
            });
            // Waiting for queue space keeps a busy transfer from losing the
            // update; the revision makes any reordering harmless.
            let task = self.runtime.spawn(async move {
                let _ = sender.send(frame).await;
            });
            self.track_task(task.abort_handle());
        }
        self.announce()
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
        let s = match self.authorized_session(peer) {
            Ok(session) => session,
            // Send later: a paired device gets it when it connects.
            Err(_)
                if kind != "clipboardSync"
                    && lock(&self.state)
                        .trusted
                        .get(peer)
                        .is_some_and(|p| p.paired) =>
            {
                ensure!(
                    serde_json::to_vec(&Control::Text {
                        id: String::new(),
                        text: text.into(),
                        kind: kind.into()
                    })?
                    .len()
                        < protocol::CHUNK_SIZE,
                    "Text is too large after encoding"
                );
                let id = uuid::Uuid::new_v4().to_string();
                self.queue_text(peer, &id, text, kind)?;
                return Ok(id);
            }
            Err(error) => return Err(error),
        };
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
        if kind != "clipboardSync" {
            Self::record_message(
                &mut lock(&self.state),
                Message {
                    id: id.clone(),
                    peer_id: peer.into(),
                    text: text.into(),
                    kind: kind.into(),
                    received_at: now(),
                    direction: "send".into(),
                    delivery: Some("sent".into()),
                },
            );
        }
        Ok(id)
    }
    /// History is bounded by count and by total text size.
    fn record_message(s: &mut State, message: Message) {
        while !s.snapshot.messages.is_empty()
            && (s.snapshot.messages.len() >= HISTORY_LIMIT
                || s.snapshot
                    .messages
                    .iter()
                    .map(|m| m.text.len())
                    .sum::<usize>()
                    + message.text.len()
                    > 256 * 1024)
        {
            s.snapshot.messages.remove(0);
        }
        s.snapshot.messages.push(message);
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
        self.check_bluetooth_size(peer, metadata.len())?;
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
            started_at: now(),
            folder: None,
        })?;
        let send = sends::PendingSend {
            id: id_text.clone(),
            peer: peer.into(),
            path: path.to_path_buf(),
            name,
            size: metadata.len(),
            folder: false,
            queued_at: now(),
        };
        // Files picked by the person outlast a restart; library downloads don't.
        if !library {
            self.remember_send(send.clone());
        }
        self.spawn_file_send(send, Some(session), library);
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
            let peer = t.peer_id.clone();
            self.forget_send_locked(&mut s, id);
            Self::forget_offer(&mut s, &peer, id);
            if s.folders_in.get(id).is_some_and(|f| f.peer == peer) {
                s.folders_in.remove(id);
            }
            peer
        };
        if let Some(s) = lock(&self.state).sessions.get(&peer) {
            s.incoming_changed.notify_one();
            let _ =
                s.tx.try_send(Frame::Control(Control::Cancel { id: id.into() }));
        }
        Ok(())
    }
    pub fn stop(&self) {
        self.stop_with_reason("quit");
    }
    /// Stop, first telling connected devices why ("quit", "paused", "sleep"
    /// or "network"), so they show it at once instead of after a timeout.
    pub fn stop_with_reason(&self, reason: &str) {
        if self.stopped.swap(true, Ordering::SeqCst) {
            return;
        }
        self.say_goodbye(reason);
        if let Some(m) = lock(&self.mdns).take() {
            let _ = m.shutdown();
        }
        {
            let state = lock(&self.state);
            for session in state.sessions.values().chain(state.standby.values()) {
                session.end();
            }
        }
        for h in lock(&self.tasks).drain(..) {
            h.abort();
        }
        let mut state = lock(&self.state);
        state.sessions.clear();
        state.standby.clear();
        state.invitation = None;
        state.snapshot.invitation_match = None;
        state.snapshot.media.clear();
        state.media_commands.clear();
        state.local_media = None;
        state.local_status = None;
        state.snapshot.statuses.clear();
        state.local_channels.clear();
        state.channel_inbox.clear();
        state.snapshot.channels.clear();
        state.snapshot.libraries.clear();
        state.snapshot.discovery_running = false;
        state.snapshot.pairing_requests.clear();
        state.snapshot.file_offers.clear();
        state.pending_offers.clear();
        state.accepted_offers.clear();
        state.guest_until = None;
        state.snapshot.guest_until = None;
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
        let seen: Vec<_> = state
            .snapshot
            .peers
            .iter()
            .map(|p| (p.id.clone(), p.last_seen))
            .collect();
        for (id, last_seen) in seen {
            if let Some(trusted) = state.trusted.get_mut(&id) {
                if trusted.last_seen < last_seen {
                    trusted.last_seen = last_seen;
                    self.trust_dirty.store(true, Ordering::SeqCst);
                }
            }
        }
        drop(state);
        self.flush_trust();
        self.flush_history();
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
        drop(state);
        self.announce_to(peer, session);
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
                .filter(|t| ["hashing", "queued", "waiting", "sending", "receiving"]
                    .contains(&t.status.as_str()))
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
    /// Ends a session. When a device's primary session ends while a standby
    /// link is up, that link takes over and this device's state is sent on it.
    fn disconnect_session(&self, id: &str) {
        if let Some((peer, standby)) = self.end_session(id) {
            self.announce_to(&peer, &standby);
        }
    }
    fn end_session(&self, id: &str) -> Option<(String, Arc<Session>)> {
        let mut s = lock(&self.state);
        s.standby.retain(|_, standby| standby.id != id);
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
            let reason = s
                .sessions
                .get(&peer)
                .and_then(|session| lock(&session.bye_reason).clone());
            s.sessions.remove(&peer);
            if let Some(standby) = s.standby.remove(&peer) {
                s.sessions.insert(peer.clone(), standby.clone());
                if let Some(p) = s.snapshot.peers.iter_mut().find(|p| p.id == peer) {
                    p.via = Some(if standby.bluetooth.load(Ordering::SeqCst) {
                        "bluetooth".into()
                    } else {
                        "lan".into()
                    });
                    p.rtt_ms = None;
                    p.presence = Presence::Connected;
                    p.last_seen = now();
                }
                // Only what was moving on the old link is affected; shared state stays.
                Self::requeue_transfers(&mut s, &peer);
                return Some((peer, standby));
            }
            s.snapshot.pairing_requests.retain(|r| r.peer_id != peer);
            let mut last_seen = None;
            if let Some(p) = s.snapshot.peers.iter_mut().find(|p| p.id == peer) {
                p.online = false;
                p.battery = None;
                p.rtt_ms = None;
                p.via = None;
                p.presence = match reason.as_deref() {
                    Some("paused") => Presence::Paused,
                    Some("sleep") => Presence::Asleep,
                    _ => Presence::Offline,
                };
                last_seen = Some(p.last_seen);
            }
            // Offline devices show when they were last seen, across restarts.
            if let (Some(trusted), Some(last_seen)) = (s.trusted.get_mut(&peer), last_seen) {
                trusted.last_seen = last_seen;
                self.mark_trust_dirty();
            }
            Self::close_replaced(&mut s, &peer);
            // Dial again now; the loop may otherwise sleep for half a minute.
            self.reconnect_check.notify_one();
        }
        None
    }
    /// Per-session state that does not survive the session.
    fn close_replaced(s: &mut State, peer: &str) {
        s.media_commands.retain(|c| c.peer_id != peer);
        s.lock_requests.retain(|p| p != peer);
        s.open_requests.retain(|(p, _)| p != peer);
        s.snapshot.actions.retain(|a| a.peer_id != peer);
        s.snapshot.media.retain(|m| m.peer_id != peer);
        s.snapshot.statuses.retain(|m| m.peer_id != peer);
        s.snapshot.channels.retain(|m| m.peer_id != peer);
        s.channel_inbox.retain(|m| m.peer_id != peer);
        s.snapshot.libraries.retain(|m| m.peer_id != peer);
        s.battery_received.remove(peer);
        Self::requeue_transfers(s, peer);
    }
    /// Transfers on a link that ended: resumable sends wait, the rest fail.
    fn requeue_transfers(s: &mut State, peer: &str) {
        Self::clear_offers(s, peer);
        // Sends to a device that can resume wait for it instead of failing.
        let resumes = s.snapshot.peers.iter().any(|p| {
            p.id == peer
                && p.capabilities
                    .as_ref()
                    .is_some_and(|c| c.contains_key("files.resume"))
        });
        for t in &mut s.snapshot.transfers {
            if t.peer_id == peer
                && !["complete", "failed", "cancelled"].contains(&t.status.as_str())
            {
                // A remembered send is resumable by definition, also right after a
                // restart when the device hasn't listed its features yet.
                let remembered = s.sends.iter().any(|send| send.id == t.id);
                if (resumes || remembered) && t.direction == "send" {
                    t.status = "queued".into();
                    t.error = None;
                } else {
                    t.status = "failed".into();
                    t.error = Some("Device disconnected".into());
                }
            }
        }
    }
}

/// Where a sent file comes from, which decides its checks and its offer.
#[derive(Clone, Copy)]
enum Origin<'a> {
    Picked,
    /// The shared library: each read checks the device may still download it.
    Library,
    /// A file of a folder being sent, at `path` inside it.
    Folder {
        folder: &'a str,
        path: &'a str,
    },
}

struct Incoming {
    file: tokio::fs::File,
    temp: PathBuf,
    name: String,
    size: u64,
    bytes: u64,
    expected_hash: String,
    hasher: Sha256,
    /// Started from bytes kept by an earlier session; `hasher` saw only the rest.
    resumed: bool,
    /// From a device that can resume, so a disconnect keeps what arrived.
    resumable: bool,
    keep: bool,
    /// For a folder's file: its parent folder and the folder's id.
    place: Option<(PathBuf, String)>,
}
impl Drop for Incoming {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_file(&self.temp);
        }
    }
}
impl Engine {
    async fn run_session<IO: SessionIo>(
        self: Arc<Self>,
        stream: TlsStream<IO>,
        link: Link,
        mut readiness: Option<oneshot::Sender<Result<ConnectReceipt>>>,
        invitation: Option<invitation::InvitationClaim>,
    ) -> Result<()> {
        let result = self
            .run_session_inner(stream, link, &mut readiness, invitation)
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
    async fn run_session_inner<IO: SessionIo>(
        self: Arc<Self>,
        mut stream: TlsStream<IO>,
        link: Link,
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
                name: local.name.clone(),
                platform: local.platform,
                device_type: local.device_type.clone(),
                port: local.port,
                paired: trusted,
                invitation,
                guest: false,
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
            device_type,
            port,
            paired,
            invitation,
            guest,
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
            valid_name(&name)
                && valid_label(&platform)
                && valid_device_type(&device_type)
                && port != 0,
            "Invalid device identity"
        );
        // It forgot this device while we were apart. Asking to pair again is a
        // person's decision, not something a reconnect should bring up.
        if trusted && !paired && !accepts_invitation && link.unattended() {
            self.drop_trust(&mut lock(&self.state), &peer_id)?;
            self.remove_partials(Some(&peer_id));
            self.leave_groups(&peer_id);
            bail!("Device removed pairing");
        }
        // A guest (guest.rs) may only dial in while the window is open and
        // never as a paired device or with an invitation.
        let guest_deadline = if guest {
            ensure!(
                accepts_invitation && invitation.is_none() && !trusted,
                "Unexpected guest"
            );
            Some(
                Self::guest_deadline(&lock(&self.state))
                    .context("This device isn’t receiving from guests right now")?,
            )
        } else {
            None
        };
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
        let session = Arc::new(Session::new(
            session_id.clone(),
            guest_deadline.unwrap_or(Instant::now() + PAIRING_TIMEOUT),
            tx,
            !accepts_invitation,
            liveness_interval(&local.device_type, &device_type),
        ));
        let mut accepted_invitation = None;
        let mut replaced: Option<Arc<Session>> = None;
        let mut duplicate = false;
        // Kept beside the other link instead of replacing or being refused by it.
        let mut standby = false;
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
            ensure!(
                state.sessions.len() < 16 || state.sessions.contains_key(&peer_id),
                "Too many device sessions"
            );
            ensure!(
                !guest
                    || (!paired
                        && !state.sessions.contains_key(&peer_id)
                        && !state.trusted.contains_key(&peer_id)
                        && Self::guest_deadline(&state) == guest_deadline),
                "Device is busy"
            );
            session.guest.store(guest, Ordering::SeqCst);
            session.answers_only.store(
                answers_only(&local.device_type, &device_type),
                Ordering::SeqCst,
            );
            let bluetooth = matches!(link, Link::Bluetooth(_));
            session.bluetooth.store(bluetooth, Ordering::SeqCst);
            if let Some(existing) = state.sessions.get(&peer_id).cloned() {
                // Both devices may dial. Each side keeps the connection dialed by
                // the lower identity; a newer dial from the same side replaces a
                // stale one. Both sides decide alike, so exactly one survives.
                let lower_dials = |dialed_locally: bool| dialed_locally == (local.id < peer_id);
                // A pairing being checked is never replaced by a repeat dial.
                let existing_bluetooth = existing.bluetooth.load(Ordering::SeqCst);
                // Wi‑Fi beats Bluetooth whichever came first.
                let keep_existing = if bluetooth != existing_bluetooth {
                    bluetooth
                } else {
                    (lower_dials(existing.dialed_locally) && !lower_dials(session.dialed_locally))
                        || (!existing.authorized.load(Ordering::SeqCst)
                            && existing.dialed_locally == session.dialed_locally)
                };
                // Both links to a paired device: the Wi‑Fi one carries everything and
                // the Bluetooth one waits, alive, to take over (both sides decide alike).
                let both = bluetooth != existing_bluetooth
                    && self.dual_links.load(Ordering::SeqCst)
                    && paired
                    && existing.authorized.load(Ordering::SeqCst)
                    && state.trusted.get(&peer_id).is_some_and(|p| p.paired);
                if both && bluetooth {
                    standby = true;
                } else if both {
                    // Wi‑Fi arrived while Bluetooth carried the device: Bluetooth stands by.
                    state.standby.insert(peer_id.clone(), existing);
                } else if keep_existing {
                    duplicate = true;
                } else {
                    replaced = Some(existing);
                    Self::close_replaced(&mut state, &peer_id);
                }
            }
            if standby {
                session.authorized.store(true, Ordering::SeqCst);
                if let Some(old) = state.standby.insert(peer_id.clone(), session.clone()) {
                    old.end();
                }
            } else if !duplicate {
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
                    self.discard_queued_for(&mut state, &peer_id);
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
                    permissions.reset_consent();
                }
                let saved = state.trusted.get(&peer_id);
                let known = saved.map(|p| p.address.clone()).unwrap_or_default();
                let mut peer = Peer::unpaired(&peer_id, &name, &platform, &device_type, &known);
                peer.addresses = saved.map(|p| p.addresses.clone()).unwrap_or_default();
                // The device listens on `port` at the address it connected from.
                if let Some(address) = link.address() {
                    peer.remember_address(&SocketAddr::new(address.ip(), port).to_string());
                }
                peer.paired = trusted && paired;
                peer.online = true;
                peer.presence = Presence::Connected;
                peer.last_seen = now();
                peer.permissions = permissions;
                // Known until the device lists them again a moment from now. A second
                // link replacing the first must not look like an older build.
                if trusted && paired {
                    peer.capabilities = state
                        .snapshot
                        .peers
                        .iter()
                        .find(|p| p.id == peer_id)
                        .and_then(|p| p.capabilities.clone());
                }
                peer.via = Some(if guest { "guest" } else { link.via() }.into());
                // The identity exchange is authenticated by the pinned certificate.
                // Keep the saved record current so a restart shows the new name
                // and dials the address the device is listening on now.
                if let Some(record) = state
                    .trusted
                    .get_mut(&peer_id)
                    .filter(|_| trusted && paired)
                {
                    if record.name != peer.name
                        || record.device_type != peer.device_type
                        || record.platform != peer.platform
                        || record.addresses != peer.addresses
                    {
                        record.name.clone_from(&peer.name);
                        record.device_type.clone_from(&peer.device_type);
                        record.platform.clone_from(&peer.platform);
                        record.address.clone_from(&peer.address);
                        record.addresses.clone_from(&peer.addresses);
                        self.mark_trust_dirty();
                    }
                }
                if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == peer_id) {
                    *p = peer;
                } else {
                    ensure!(
                        state.snapshot.peers.len() < 256,
                        "Too many discovered devices"
                    );
                    state.snapshot.peers.push(peer);
                }
                if !session.authorized.load(Ordering::SeqCst) && !guest {
                    state.snapshot.pairing_requests.push(PairingRequest {
                        id: session_id.clone(),
                        peer_id: peer_id.clone(),
                        peer_name: name,
                        verification_code: code,
                        approved_locally: false,
                        from_code: invitation_id.is_some() || expected_invitation.is_some(),
                        bluetooth_attempt: match link {
                            Link::Bluetooth(Some(attempt)) => Some(attempt.to_string()),
                            _ => None,
                        },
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
        }
        if duplicate {
            let _ = protocol::write_frame(
                &mut stream,
                Frame::Control(Control::Bye {
                    reason: "duplicate".into(),
                }),
            )
            .await;
            bail!("Device already connected");
        }
        let _cleanup = SessionCleanup {
            engine: self.clone(),
            session: session.clone(),
        };
        if let Some(old) = replaced {
            let _ = old.tx.try_send(Frame::Control(Control::Bye {
                reason: "duplicate".into(),
            }));
            old.end();
        }
        if session.authorized.load(Ordering::SeqCst) && !standby {
            self.announce_to(&peer_id, &session);
        }
        // A rename after our identity message, but before this session was
        // registered, was not broadcast to it. Send the current profile now.
        if let Control::Profile {
            name, device_type, ..
        } = self.local_profile()
        {
            if name != local.name || device_type != local.device_type {
                let _ = session.tx.try_send(Frame::Control(self.local_profile()));
            }
        }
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
        let mut writer = tokio::spawn(async move {
            let mut battery = BatteryDispatch::default();
            let mut battery_due = Instant::now();
            loop {
                let frame = tokio::select! {
                    frame = rx.recv() => match frame { Some(frame) => Some(frame), None => break },
                    _ = writer_session.closing.notified() => None,
                    _ = writer_session.battery_changed.notified() => {
                        battery_due = Instant::now();
                        None
                    },
                    _ = tokio::time::sleep_until(tokio::time::Instant::from_std(battery_due)) => {
                        let Some(engine) = writer_engine.upgrade() else { break };
                        // Stopping still writes what is queued (the goodbye); no more readings.
                        if engine.stopped.load(Ordering::SeqCst) {
                            battery_due = Instant::now() + Duration::from_secs(3600);
                            continue;
                        }
                        let instant = Instant::now();
                        let mut guard = lock(&engine.state);
                        let (frame, next, expired) = battery.prepare(
                            guard.quiet(), &writer_peer, &writer_session, instant
                        );
                        if expired { guard.touch(); }
                        drop(guard);
                        battery_due = instant + next;
                        frame
                    }
                };
                let last_word = || lock(&writer_session.last_word).clone().map(Frame::Control);
                let Some(mut frame) = frame.or_else(last_word) else {
                    continue;
                };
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
                // Checked last: nothing queued before the end may still reach the device.
                let ended = last_word();
                let closing = ended.is_some();
                frame = ended.unwrap_or(frame);
                let goodbye = closing || matches!(&frame, Frame::Control(Control::Bye { .. }));
                if protocol::write_frame(&mut write, frame).await.is_err() {
                    break;
                }
                if goodbye {
                    // A goodbye is the last frame: close our side cleanly (close_notify, FIN),
                    // so the device reads it rather than a reset.
                    let _ = write.shutdown().await;
                    break;
                }
            }
            writer_session.bye_written.store(true, Ordering::SeqCst);
        });
        let ping_session = session.clone();
        let heartbeat = tokio::spawn(async move {
            let mut skipped = 0;
            loop {
                let asked = tokio::select! {
                    _ = tokio::time::sleep(ping_session.interval) => false,
                    _ = ping_session.ping_now.notified() => true,
                };
                if !asked
                    && skipped < QUIET_PINGS
                    && ping_session.answers_only.load(Ordering::SeqCst)
                    && lock(&ping_session.heard).elapsed() < ping_session.interval * 2
                {
                    skipped += 1;
                    continue;
                }
                skipped = 0;
                let nonce = u64::from_le_bytes(
                    uuid::Uuid::new_v4().as_bytes()[..8]
                        .try_into()
                        .unwrap_or_default(),
                );
                {
                    let mut pings = lock(&ping_session.pings);
                    pings.retain(|_, sent| sent.elapsed() < ping_session.interval * 4);
                    pings.insert(nonce, Instant::now());
                }
                if ping_session
                    .tx
                    .send(Frame::Control(Control::Ping { nonce }))
                    .await
                    .is_err()
                {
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
        ensure!(
            !session.ended.load(Ordering::SeqCst),
            "Device session ended"
        );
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
        if session.is_closing() && !session.bye_written.load(Ordering::SeqCst) {
            let _ = tokio::time::timeout(LAST_WORD_TIMEOUT, &mut writer).await;
        }
        session.reader_done.store(true, Ordering::SeqCst);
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
        let mut incoming = resume::IncomingFiles::default();
        let guest = session.guest.load(Ordering::SeqCst);
        let mut seen = HashSet::new();
        let mut last_library_request: Option<Instant> = None;
        let mut profile_revision = 0;
        let mut profile_times = std::collections::VecDeque::<Instant>::new();
        let mut deferred_profile: Option<(String, String)> = None;
        loop {
            // Keep draining while the writer queues and sends our goodbye,
            // then until the device closes. Exiting before bye_written would
            // abort that writer and lose the reason. stop_with_reason bounds
            // this drain before aborting the session.
            // The same goes for the last word of a session the person ended.
            let draining = self.stopped.load(Ordering::SeqCst) || session.is_closing();
            ensure!(
                session.is_closing()
                    || session.authorized.load(Ordering::SeqCst)
                    || Instant::now() < session.pairing_deadline,
                "Pairing expired"
            );
            // Preserve a partially read frame while reacting to local revocation.
            // Three silent ping intervals, plus slack for a busy link.
            let pending = tokio::time::timeout(
                session.interval * 3 + Duration::from_secs(2),
                protocol::read_frame(&mut read),
            );
            tokio::pin!(pending);
            let pairing_expiry =
                tokio::time::sleep_until(tokio::time::Instant::from_std(session.pairing_deadline));
            tokio::pin!(pairing_expiry);
            let frame = loop {
                tokio::select! {
                    result=&mut pending=>break result.context("Device timed out")??,
                    _=session.incoming_changed.notified()=>{incoming.retain(|id,_|!session.is_closing()&&self.transfer_status(id)!="cancelled");}
                    _=&mut pairing_expiry, if !session.authorized.load(Ordering::SeqCst) && !session.is_closing()=>{
                        // Consent may have completed while this read was waiting.
                        ensure!(session.authorized.load(Ordering::SeqCst), "Pairing expired");
                    }
                }
            };
            if draining || self.stopped.load(Ordering::SeqCst) || session.is_closing() {
                continue;
            }
            // A frame and expiry can become ready together. Check again before
            // applying any approval or protected operation from that frame.
            ensure!(
                session.authorized.load(Ordering::SeqCst)
                    || Instant::now() < session.pairing_deadline,
                "Pairing expired"
            );
            if guest {
                ensure!(
                    Self::current_guest(&lock(&self.state), peer, &session)
                        && Self::guest_frame(&frame),
                    "Guest session ended"
                );
            }
            *lock(&session.heard) = Instant::now();
            // Last-seen is persisted on disconnect; ticking it is not news.
            if let Some(p) = lock(&self.state)
                .quiet()
                .snapshot
                .peers
                .iter_mut()
                .find(|p| p.id == peer)
            {
                p.last_seen = now();
            }
            // A profile held back by the rate limit is applied once it allows.
            self.apply_deferred_profile(peer, &session, &mut deferred_profile, &mut profile_times)?;
            match frame {
                Frame::Control(Control::Ping { nonce }) => {
                    session
                        .tx
                        .send(Frame::Control(Control::Pong { nonce }))
                        .await?;
                }
                Frame::Control(Control::Pong { nonce }) => {
                    let sent = lock(&session.pings).remove(&nonce);
                    if let Some(sent) = sent {
                        self.record_rtt(peer, &session, sent.elapsed());
                    }
                }
                Frame::Control(Control::Bye { reason }) => {
                    ensure!(
                        ["quit", "paused", "sleep", "network", "duplicate"]
                            .contains(&reason.as_str()),
                        "Invalid goodbye"
                    );
                    *lock(&session.bye_reason) = Some(reason);
                    bail!("Device said goodbye");
                }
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
                    ensure!(s.carries(peer, &session), "Stale device session");
                    Self::invalidate_pairing(&mut s, peer, &session);
                    // It may come over the standby link; the other one ends as well.
                    let other = s
                        .sessions
                        .get(peer)
                        .filter(|current| current.id != session.id)
                        .cloned();
                    if let Some(other) = &other {
                        other.authorized.store(false, Ordering::SeqCst);
                    }
                    let saved = self.drop_trust(&mut s, peer);
                    drop(s);
                    if let Some(other) = other {
                        other.end();
                        self.disconnect_session(&other.id);
                    }
                    saved?;
                    self.remove_partials(Some(peer));
                    self.leave_groups(peer);
                    bail!("Device removed pairing");
                }
                Frame::Control(Control::Hello { .. } | Control::InvitationAccepted { .. }) => {
                    bail!("Unexpected identity message")
                }
                Frame::Control(Control::Profile {
                    name,
                    device_type,
                    revision,
                }) => {
                    ensure!(
                        valid_name(&name) && valid_device_type(&device_type),
                        "Invalid device profile"
                    );
                    // An older profile is ignored, not fatal.
                    if revision <= profile_revision {
                        continue;
                    }
                    profile_revision = revision;
                    deferred_profile = Some((name, device_type));
                    self.apply_deferred_profile(
                        peer,
                        &session,
                        &mut deferred_profile,
                        &mut profile_times,
                    )?;
                }
                frame => {
                    // Both people approved, and the other device finished first: finish
                    // here as well. This repeats every check on the request, so one
                    // that was withdrawn or expired still ends the session.
                    if !session.authorized.load(Ordering::SeqCst)
                        && session.local_approved.load(Ordering::SeqCst)
                        && session.remote_approved.load(Ordering::SeqCst)
                    {
                        self.complete_pairing(peer, &session)?;
                    }
                    // A guest may only offer files (guest.rs); nothing else.
                    ensure!(
                        (session.authorized.load(Ordering::SeqCst)
                            && lock(&self.state).trusted.contains_key(peer))
                            || (guest && Self::guest_frame(&frame)),
                        "Unpaired device attempted a protected action"
                    );
                    let (frame, placement) = self.place(peer, frame)?;
                    match frame {
                        Frame::Control(Control::Grants { allowed, revision }) => {
                            self.receive_grants(peer, &session, allowed, revision)?;
                        }
                        Frame::Control(Control::Action {
                            kind,
                            active,
                            value,
                        }) => {
                            self.receive_action(peer, &session, &kind, active, value)?;
                        }
                        Frame::Control(Control::ActionState {
                            kind,
                            active,
                            error,
                        }) => {
                            self.receive_action_state(peer, &kind, active, error)?;
                        }
                        Frame::Control(Control::GrantRequest { feature }) => {
                            self.receive_grant_request(peer, &session, &feature)?;
                        }
                        Frame::Control(Control::Capabilities { features }) => {
                            self.receive_capabilities(peer, &session, features)?;
                        }
                        Frame::Control(Control::Delivered { id }) => {
                            self.receive_receipt(peer, &id, "delivered")?;
                        }
                        Frame::Control(Control::Opened { id }) => {
                            self.receive_receipt(peer, &id, "opened")?;
                        }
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
                        Frame::Control(Control::PhoneStatus { status }) => {
                            self.receive_status(peer, status)?;
                        }
                        Frame::Control(Control::Channel {
                            channel,
                            key,
                            op,
                            body,
                        }) => {
                            self.receive_channel(peer, &channel, &key, &op, body)?;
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
                                    // Not quiet: waiters on state changes (the Android pump) wake for it.
                                    state.media_commands.push(command);
                                    // The player provider acts at once, not on a tick.
                                    self.media_commands_ready.notify_one();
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
                            Self::record_message(
                                &mut s,
                                Message {
                                    id: id.clone(),
                                    peer_id: peer.into(),
                                    text,
                                    kind,
                                    received_at: now(),
                                    direction: "receive".into(),
                                    delivery: None,
                                },
                            );
                            drop(s);
                            let _ = session
                                .tx
                                .try_send(Frame::Control(Control::Delivered { id }));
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
                            let partial =
                                resume::partial_path(&self.config.receive_dir, peer, &sha256, size);
                            let resumable = self.peer_lists(peer, "files.resume")
                                && !incoming.values().any(|f| f.temp == partial);
                            let permit = session.tx.reserve().await?;
                            let accepted = (|| -> Result<Option<Incoming>> {
                                let mut state = lock(&self.state);
                                ensure!(
                                    state
                                        .sessions
                                        .get(peer)
                                        .is_some_and(|s| Arc::ptr_eq(s, &session))
                                        && (!guest || Self::current_guest(&state, peer, &session)),
                                    "Device disconnected"
                                );
                                if matches!(placement, folders::Placement::Refused) {
                                    permit.send(Frame::Control(Control::FileResult {
                                        id: id.clone(),
                                        ok: false,
                                        error: Some(offers::OFFER_DECLINED.into()),
                                    }));
                                    return Ok(None);
                                }
                                if !guest
                                    && !state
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
                                // A guest's files are always asked about.
                                if matches!(placement, folders::Placement::Plain)
                                    && (guest
                                        || state
                                            .trusted
                                            .get(peer)
                                            .is_some_and(|p| p.permissions.ask_files))
                                {
                                    // Ask the person; a sender that understands waits longer.
                                    if Self::hold_offer(
                                        &mut state, peer, &id, &name, size, &sha256, None,
                                    ) {
                                        let guest_name = state
                                            .snapshot
                                            .peers
                                            .iter()
                                            .find(|p| p.id == peer)
                                            .map(|p| p.name.clone())
                                            .filter(|_| guest);
                                        if let Some(offer) = state
                                            .snapshot
                                            .file_offers
                                            .iter_mut()
                                            .find(|o| o.id == id)
                                        {
                                            offer.guest_name = guest_name;
                                        }
                                        let waits = guest
                                            || state.snapshot.peers.iter().any(|p| {
                                                p.id == peer
                                                    && p.capabilities.as_ref().is_some_and(|c| {
                                                        c.contains_key("files.ask")
                                                    })
                                            });
                                        if waits {
                                            permit.send(Frame::Control(Control::FileWaiting {
                                                id: id.clone(),
                                            }));
                                        }
                                    } else {
                                        permit.send(Frame::Control(Control::FileResult {
                                            id: id.clone(),
                                            ok: false,
                                            error: Some(offers::OFFER_DECLINED.into()),
                                        }));
                                    }
                                    return Ok(None);
                                }
                                ensure!(incoming.len() < 4, "Too many incoming files");
                                let mut pending = self.open_incoming(
                                    resumable.then_some(peer),
                                    true,
                                    &name,
                                    size,
                                    &sha256,
                                )?;
                                let (shown, folder) = match &placement {
                                    folders::Placement::Folder { folder, dir, shown } => {
                                        pending.place = Some((dir.clone(), folder.clone()));
                                        (shown.clone(), Some(folder.clone()))
                                    }
                                    _ => (name.clone(), None),
                                };
                                // A resumed file takes over the row its interrupted
                                // attempt left behind.
                                state.snapshot.transfers.retain(|t| {
                                    !(t.id == id
                                        && t.peer_id == peer
                                        && t.direction == "receive"
                                        && t.status == "failed")
                                });
                                Self::add_transfer_locked(
                                    &mut state,
                                    Transfer {
                                        id: id.clone(),
                                        peer_id: peer.into(),
                                        file_name: shown,
                                        total_bytes: size,
                                        transferred_bytes: pending.bytes,
                                        direction: "receive".into(),
                                        status: "receiving".into(),
                                        error: None,
                                        started_at: now(),
                                        folder,
                                    },
                                )?;
                                // Queue acceptance before a concurrent revocation
                                // can queue its negative completion.
                                permit.send(Frame::Control(if pending.bytes > 0 {
                                    Control::FileResume {
                                        id: id.clone(),
                                        offset: pending.bytes,
                                    }
                                } else {
                                    Control::FileAccept { id: id.clone() }
                                }));
                                Ok(Some(pending))
                            })()?;
                            if let Some(pending) = accepted {
                                incoming.insert(id, pending);
                            }
                        }
                        Frame::Control(Control::FolderOffer {
                            id,
                            name,
                            files,
                            size,
                        }) => {
                            uuid::Uuid::parse_str(&id)?;
                            ensure!(
                                seen.len() < 4096 && seen.insert(id.clone()),
                                "Repeated transfer identifier"
                            );
                            protocol::validate_file_name(&name)?;
                            ensure!(
                                (1..=folders::MAX_FILES as u32).contains(&files)
                                    && size <= folders::MAX_FOLDER_SIZE,
                                "Invalid folder manifest"
                            );
                            let takes_folders = self
                                .config
                                .extra_features
                                .iter()
                                .any(|f| f == "files.folders");
                            let reply = {
                                let mut state = lock(&self.state);
                                let permissions =
                                    state.trusted.get(peer).map(|p| p.permissions.clone());
                                let known =
                                    state.folders_in.get(&id).is_some_and(|f| f.peer == peer);
                                if !takes_folders {
                                    Control::FileResult {
                                        id,
                                        ok: false,
                                        error: Some(offers::OFFER_DECLINED.into()),
                                    }
                                } else if !permissions.as_ref().is_some_and(|p| p.receive_files) {
                                    Control::FileResult {
                                        id,
                                        ok: false,
                                        error: Some(FILE_PERMISSION_DENIED.into()),
                                    }
                                } else if !known && permissions.is_some_and(|p| p.ask_files) {
                                    if Self::hold_offer(
                                        &mut state,
                                        peer,
                                        &id,
                                        &name,
                                        size,
                                        "",
                                        Some(files),
                                    ) {
                                        Control::FileWaiting { id }
                                    } else {
                                        Control::FileResult {
                                            id,
                                            ok: false,
                                            error: Some(offers::OFFER_DECLINED.into()),
                                        }
                                    }
                                } else {
                                    self.accept_folder(&mut state, peer, &id, &name, files, size)?
                                }
                            };
                            session.tx.send(Frame::Control(reply)).await?;
                        }
                        Frame::Control(Control::FileWaiting { id }) => {
                            let mut state = lock(&self.state);
                            if let Some(transfer) = state.snapshot.transfers.iter_mut().find(|t| {
                                t.id == id
                                    && t.peer_id == peer
                                    && t.direction == "send"
                                    && t.status == "queued"
                            }) {
                                transfer.status = "waiting".into();
                            }
                        }
                        Frame::Control(
                            Control::FileAccept { ref id } | Control::FileResume { ref id, .. },
                        ) => {
                            let offset = match &frame {
                                Frame::Control(Control::FileResume { offset, .. }) => *offset,
                                _ => 0,
                            };
                            let id = id.clone();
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
                                    "queued" | "waiting" => {
                                        transfer.status = "sending".into();
                                        if offset > 0 {
                                            state.resume_from.insert(id.clone(), offset);
                                        }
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
                            self.begin_accepted(peer, &session, &id, &mut incoming)?;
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
                            if let Some(result) = self.finish_folder(peer, &id) {
                                session.tx.send(Frame::Control(result)).await?;
                                continue;
                            }
                            if self.transfer_status(&id) == "cancelled" {
                                incoming.remove(&id);
                                continue;
                            }
                            self.begin_accepted(peer, &session, &id, &mut incoming)?;
                            let mut file =
                                incoming.remove(&id).context("Unexpected file completion")?;
                            file.file.flush().await?;
                            // A resumed file is hashed whole: its kept prefix included.
                            let digest = if file.resumed {
                                resume::hash_file(&file.temp).await?
                            } else {
                                hex::encode(file.hasher.clone().finalize())
                            };
                            let valid = file.bytes == file.size && digest == file.expected_hash;
                            let mut error = None;
                            let published = if valid {
                                file.file.sync_all().await?;
                                let published =
                                    self.publish_incoming(peer, &session, &id, &file)?;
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
                                    "queued" | "waiting" => !ok,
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
                            // Known reasons map to this build's own text; a peer's wording is never shown.
                            let error = error.map(|error| {
                                [
                                    FILE_PERMISSION_DENIED,
                                    offers::OFFER_DECLINED,
                                    offers::OFFER_UNANSWERED,
                                ]
                                .into_iter()
                                .find(|known| *known == error)
                                .unwrap_or("Receiving device could not verify or save the file")
                                .to_owned()
                            });
                            self.update_transfer(
                                &id,
                                if ok { "complete" } else { "failed" },
                                None,
                                error,
                            );
                            self.forget_send(&id);
                        }
                        Frame::Control(Control::Cancel { id }) => {
                            incoming.remove(&id);
                            let mut state = lock(&self.state);
                            Self::forget_offer(&mut state, peer, &id);
                            if state.folders_in.get(&id).is_some_and(|f| f.peer == peer) {
                                state.folders_in.remove(&id);
                            }
                            if let Some(t) = state.snapshot.transfers.iter_mut().find(|t| {
                                t.id == id
                                    && t.peer_id == peer
                                    && ["hashing", "queued", "waiting", "sending", "receiving"]
                                        .contains(&t.status.as_str())
                            }) {
                                t.status = "cancelled".into();
                                self.forget_send_locked(&mut state, &id);
                            }
                        }
                        _ => bail!("Unexpected protocol message"),
                    }
                }
            }
        }
    }
    /// Apply the latest received profile unless this session already used its
    /// burst. Only an authenticated session can rename a device; discovery
    /// announcements never change the name of a paired device.
    fn apply_deferred_profile(
        &self,
        peer: &str,
        session: &Session,
        deferred: &mut Option<(String, String)>,
        times: &mut std::collections::VecDeque<Instant>,
    ) -> Result<()> {
        if deferred.is_none() {
            return Ok(());
        }
        let instant = Instant::now();
        while times
            .front()
            .is_some_and(|t| instant.duration_since(*t) >= PROFILE_WINDOW)
        {
            times.pop_front();
        }
        if times.len() >= PROFILE_BURST {
            return Ok(());
        }
        let Some((name, device_type)) = deferred.take() else {
            return Ok(());
        };
        times.push_back(instant);
        let mut state = lock(&self.state);
        ensure!(state.carries(peer, session), "Stale device session");
        if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == peer) {
            p.name.clone_from(&name);
            p.device_type.clone_from(&device_type);
        }
        // Before approval the new name only relabels this pairing request.
        for request in state
            .snapshot
            .pairing_requests
            .iter_mut()
            .filter(|r| r.peer_id == peer && r.id == session.id)
        {
            request.peer_name.clone_from(&name);
        }
        if session.authorized.load(Ordering::SeqCst) {
            if let Some(record) = state.trusted.get_mut(peer).filter(|p| p.paired) {
                if record.name != name || record.device_type != device_type {
                    record.name = name;
                    record.device_type = device_type;
                    self.mark_trust_dirty();
                }
            }
        }
        Ok(())
    }
    fn publish_incoming(
        &self,
        peer: &str,
        session: &Arc<Session>,
        id: &str,
        file: &Incoming,
    ) -> Result<bool> {
        let mut state = lock(&self.state);
        let allowed = Self::current_guest(&state, peer, session)
            || (session.authorized.load(Ordering::SeqCst)
                && state
                    .sessions
                    .get(peer)
                    .is_some_and(|s| Arc::ptr_eq(s, session))
                && state
                    .trusted
                    .get(peer)
                    .is_some_and(|p| p.permissions.receive_files));
        let active = state.snapshot.transfers.iter().any(|t| {
            t.id == id && t.peer_id == peer && t.direction == "receive" && t.status == "receiving"
        });
        if !allowed || !active {
            return Ok(false);
        }
        // The grant check and atomic publication share the permission-update lock.
        // No revocation can commit between this check and publication.
        let name = match &file.place {
            Some((dir, folder)) => {
                std::fs::create_dir_all(dir)?;
                let leaf = self.publish_file_in(dir, &file.temp, &file.name)?;
                Self::folder_file_done(&mut state, folder, file.bytes);
                // Shown and opened by its path inside the receive folder.
                dir.join(leaf)
                    .strip_prefix(&self.config.receive_dir)?
                    .components()
                    .map(|c| c.as_os_str().to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
                    .join("/")
            }
            None => self.publish_file(&file.temp, &file.name)?,
        };
        if let Some(t) = state.snapshot.transfers.iter_mut().find(|t| t.id == id) {
            t.status = "complete".into();
            t.transferred_bytes = file.bytes;
            t.file_name = name;
            t.error = None;
        }
        Ok(true)
    }
    fn publish_file(&self, temp: &Path, name: &str) -> Result<String> {
        self.publish_file_in(&self.config.receive_dir, temp, name)
    }
    fn publish_file_in(&self, dir: &Path, temp: &Path, name: &str) -> Result<String> {
        // Publish atomically without replacing an existing file. Both locations
        // are under the receive directory, on one file system as renameat2 needs.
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
            let path = dir.join(&name);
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
        origin: Origin<'_>,
    ) -> Result<()> {
        let (name, size) = manifest;
        let library = matches!(origin, Origin::Library);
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
        let offer = match origin {
            Origin::Folder { folder, path } => Control::FolderFile {
                id: id_text.clone(),
                folder: folder.into(),
                path: path.into(),
                size,
                sha256: hash,
            },
            Origin::Picked | Origin::Library => Control::FileOffer {
                id: id_text.clone(),
                name: name.into(),
                size,
                sha256: hash,
            },
        };
        session.tx.send(Frame::Control(offer)).await?;
        let offered = tokio::time::Instant::now();
        loop {
            ensure!(!session.tx.is_closed(), "Device disconnected");
            let status = self.transfer_status(&id_text);
            let limit = match status.as_str() {
                "queued" => Duration::from_secs(20),
                // The receiver is asking its owner.
                "waiting" => offers::OFFER_WAIT,
                _ => break,
            };
            ensure!(
                offered.elapsed() < limit,
                "Receiving device did not accept this file"
            );
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        ensure!(
            self.transfer_status(&id_text) == "sending",
            "Transfer stopped"
        );
        file = tokio::fs::File::open(path).await?;
        let offset = lock(&self.state).resume_from.remove(&id_text).unwrap_or(0);
        ensure!(
            offset <= size,
            "Receiving device asked for an invalid resume point"
        );
        if offset > 0 {
            use tokio::io::AsyncSeekExt;
            file.seek(std::io::SeekFrom::Start(offset)).await?;
            self.update_transfer(&id_text, "sending", Some(offset), None);
        }
        let mut sent = offset;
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
        ensure!(
            self.transfer_status(&id_text) == "complete",
            "File was not confirmed"
        );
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
        let Ok(service) = self.service_info() else {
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
                match event {
                    mdns_sd::ServiceEvent::ServiceResolved(info) => e.discovered(&info),
                    mdns_sd::ServiceEvent::ServiceRemoved(_, fullname) => e.undiscovered(&fullname),
                    _ => {}
                }
            }
        });
        self.track_task(task.abort_handle());
    }
    /// TXT records are unauthenticated. They label Nearby devices only; a
    /// paired device is renamed only by its own authenticated profile message.
    fn discovered(&self, info: &mdns_sd::ResolvedService) {
        let Some(id) = info.get_property_val_str("id") else {
            return;
        };
        if id == self.identity.id || id.len() != 64 || hex::decode(id).is_err() {
            return;
        }
        let Some(ip) = info
            .get_addresses()
            .iter()
            .find(|ip| ip.is_ipv4())
            .or_else(|| info.get_addresses().iter().next())
        else {
            return;
        };
        self.observe(
            id,
            info.get_property_val_str("name").unwrap_or("Nearby device"),
            info.get_property_val_str("platform").unwrap_or("unknown"),
            info.get_property_val_str("type").unwrap_or("unknown"),
            SocketAddr::new(ip.to_ip_addr(), info.get_port()),
        );
    }
    /// One sighting from discovery or the beacon: an unauthenticated label.
    pub(crate) fn observe(
        &self,
        id: &str,
        name: &str,
        platform: &str,
        device_type: &str,
        address: SocketAddr,
    ) {
        if id == self.identity.id || id.len() != 64 || hex::decode(id).is_err() {
            return;
        }
        let name = name.trim();
        let device_type = if valid_device_type(device_type) {
            device_type
        } else {
            "unknown"
        };
        if !valid_name(name) || !valid_label(platform) || address.port() == 0 {
            return;
        }
        let address = address.to_string();
        let mut state = lock(&self.state);
        let trusted = state.trusted.contains_key(id);
        if let Some(index) = state.snapshot.peers.iter().position(|p| p.id == id) {
            let p = &state.snapshot.peers[index];
            if p.online {
                return;
            }
            let unchanged = p.address == address
                && (trusted
                    || (p.name == name && p.platform == platform && p.device_type == device_type));
            let p = if unchanged {
                &mut state.quiet().snapshot.peers[index]
            } else {
                &mut state.snapshot.peers[index]
            };
            p.last_seen = now();
            if trusted {
                p.remember_address(&address);
                // Dial now rather than at the next reconnect tick.
                self.reconnect_now.notify_one();
            } else {
                p.address = address;
                p.name = name.into();
                p.platform = platform.into();
                p.device_type = device_type.into();
            }
        } else if state.snapshot.peers.len() < 256 {
            let mut peer = Peer::unpaired(id, name, platform, device_type, &address);
            peer.last_seen = now();
            state.snapshot.peers.push(peer);
        }
    }
    /// A Nearby device that stops announcing leaves the list. Paired devices
    /// stay, shown as offline.
    fn undiscovered(&self, fullname: &str) {
        let Some(prefix) = fullname
            .strip_prefix("OneConnect-")
            .and_then(|rest| rest.split('.').next())
            .filter(|prefix| prefix.len() == 12)
        else {
            return;
        };
        let mut guard = lock(&self.state);
        let state = &mut *guard;
        state.snapshot.peers.retain(|p| {
            !p.id.starts_with(prefix)
                || p.paired
                || p.online
                || state.trusted.contains_key(&p.id)
                || state.sessions.contains_key(&p.id)
        });
    }
}
