// SPDX-License-Identifier: GPL-3.0-only
//! Real-time state: subscriptions, grants and receipts between devices,
//! presence, reconnection and fallback discovery.
use super::*;

const BACKOFF_START: Duration = Duration::from_millis(500);
pub(crate) const BACKOFF_LIMIT: Duration = Duration::from_secs(30);
/// A phone pays for every dial in battery. PCs keep dialing it, and an
/// announcement or network change still makes it dial at once.
pub(crate) const MOBILE_BACKOFF_LIMIT: Duration = Duration::from_secs(300);
pub(crate) fn backoff_limit(device_type: &str) -> Duration {
    if ["phone", "tablet"].contains(&device_type) {
        MOBILE_BACKOFF_LIMIT
    } else {
        BACKOFF_LIMIT
    }
}
/// Dials to different devices at the same time.
const MAX_DIALS: usize = 4;
const ADDRESS_STAGGER: Duration = Duration::from_millis(250);
const GRANT_REQUEST_INTERVAL: Duration = Duration::from_secs(60);
const BEACON_INTERVAL: Duration = Duration::from_secs(300);
const HOUSEKEEPING_INTERVAL: Duration = Duration::from_secs(10);

/// What the engine itself can do; platforms add what their providers share.
const ENGINE_FEATURES: [&str; 14] = [
    "files",
    "files.ask",
    "files.resume",
    "text",
    "clipboard",
    "library",
    "media.control",
    "ping",
    "profile",
    "grants",
    "grants.request",
    "receipts",
    "status",
    "status.dnd",
];

impl Engine {
    /// The current revision with its snapshot, and a receiver that wakes on
    /// every later change. Taken under the state lock, so no change can fall
    /// between the snapshot and the first wake-up.
    pub fn subscribe(&self) -> (u64, Snapshot, tokio::sync::watch::Receiver<u64>) {
        let mut state = lock(&self.state);
        Self::expire(&mut state);
        let receiver = self.state.changes.subscribe();
        (state.revision, state.snapshot.clone(), receiver)
    }
    pub fn revision(&self) -> u64 {
        lock(&self.state).revision
    }
    /// Wait up to `timeout` for a revision newer than `since`. For callers on
    /// their own thread, such as Android's event pump.
    pub fn wait_for_change(&self, since: u64, timeout: Duration) -> u64 {
        let mut receiver = self.state.changes.subscribe();
        if *receiver.borrow_and_update() > since {
            return self.revision();
        }
        let _ = self.runtime.block_on(async {
            tokio::time::timeout(timeout, async {
                while receiver.changed().await.is_ok() {
                    if *receiver.borrow_and_update() > since {
                        break;
                    }
                }
            })
            .await
        });
        self.revision()
    }

    /// Sent once a session is authorized: what this build can do and what
    /// this device currently allows the peer.
    pub(crate) fn announce_to(&self, peer: &str, session: &Session) {
        self.send_capabilities(session);
        self.send_grants(peer, session);
        self.flush_outbox(peer, session);
    }
    fn send_capabilities(&self, session: &Session) {
        let optional = lock(&self.state).optional_features.clone();
        let features: BTreeMap<String, u16> = ENGINE_FEATURES
            .iter()
            .map(|feature| (*feature).to_owned())
            .chain(self.config.extra_features.iter().cloned())
            .chain(optional)
            .filter(|feature| !feature.is_empty() && feature.len() <= 40)
            .map(|feature| (feature, 1))
            .collect();
        let _ = session
            .tx
            .try_send(Frame::Control(Control::Capabilities { features }));
    }
    /// What this device can do only at times, such as a phone's screen lock
    /// while its helper runs. Connected devices hear of a change at once.
    pub fn set_optional_features(&self, features: Vec<String>) {
        let sessions: Vec<_> = {
            let mut state = lock(&self.state);
            if state.optional_features == features {
                return;
            }
            state.quiet().optional_features = features;
            state
                .sessions
                .values()
                .filter(|s| s.authorized.load(Ordering::SeqCst))
                .cloned()
                .collect()
        };
        for session in sessions {
            self.send_capabilities(&session);
        }
    }
    pub(crate) fn send_grants(&self, peer: &str, session: &Session) {
        if !session.authorized.load(Ordering::SeqCst) {
            return;
        }
        let frame = {
            let mut state = lock(&self.state);
            let Some(permissions) = state.trusted.get(peer).map(|p| p.permissions.clone()) else {
                return;
            };
            let quiet = state.quiet();
            quiet.grants_revision = (quiet.grants_revision + 1).max(now_millis());
            Control::Grants {
                allowed: granted(&permissions),
                revision: quiet.grants_revision,
            }
        };
        let tx = session.tx.clone();
        let task = self.runtime.spawn(async move {
            let _ = tx.send(Frame::Control(frame)).await;
        });
        self.track_task(task.abort_handle());
    }
    pub(crate) fn receive_grants(
        &self,
        peer: &str,
        session: &Session,
        allowed: Vec<String>,
        revision: u64,
    ) -> Result<()> {
        ensure!(
            allowed.len() <= 32 && allowed.iter().all(|f| f.len() <= 40),
            "Invalid grants"
        );
        let mut state = lock(&self.state);
        ensure!(
            state.sessions.get(peer).is_some_and(|s| s.id == session.id),
            "Stale device session"
        );
        if state
            .peer_grants_revision
            .get(peer)
            .is_some_and(|known| *known >= revision)
        {
            return Ok(());
        }
        state
            .quiet()
            .peer_grants_revision
            .insert(peer.into(), revision);
        // Unknown features from a newer build are kept for display only;
        // a peer's grants never change what this device allows.
        let mut allowed: Vec<String> = allowed;
        allowed.sort();
        allowed.dedup();
        if let Some(p) = state.snapshot.peers.iter().find(|p| p.id == peer) {
            if p.grants_from_peer.as_ref() == Some(&allowed) {
                return Ok(());
            }
        }
        if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == peer) {
            p.grants_from_peer = Some(allowed);
        }
        Self::drop_withdrawn_channels(&mut state, peer);
        Ok(())
    }
    pub(crate) fn receive_capabilities(
        &self,
        peer: &str,
        session: &Session,
        features: BTreeMap<String, u16>,
    ) -> Result<()> {
        ensure!(
            features.len() <= 64 && features.keys().all(|f| !f.is_empty() && f.len() <= 40),
            "Invalid capabilities"
        );
        let mut state = lock(&self.state);
        ensure!(
            state.sessions.get(peer).is_some_and(|s| s.id == session.id),
            "Stale device session"
        );
        if let Some(p) = state.snapshot.peers.iter_mut().find(|p| p.id == peer) {
            p.capabilities = Some(features);
        }
        drop(state);
        self.send_status(peer, session);
        self.send_channel_state(peer, session);
        Ok(())
    }
    /// "Ask Pixel 9": ask a device for access that only it can grant.
    pub fn request_grant(&self, peer: &str, feature: &str) -> Result<()> {
        ensure!(GRANT_FEATURES.contains(&feature), "Unknown feature");
        let session = self.authorized_session(peer)?;
        // Builds before actions reject requests for them, so ask only devices that list them.
        if ACTIONS.contains(&feature) || feature == "status" || channel::needs_channel(feature) {
            let shown_by: Vec<&str> = channel::CHANNELS
                .iter()
                .filter(|(_, grant)| *grant == feature)
                .map(|(c, _)| *c)
                .chain([feature])
                .collect();
            ensure!(
                lock(&self.state).snapshot.peers.iter().any(|p| p.id == peer
                    && p.capabilities
                        .as_ref()
                        .is_some_and(|c| shown_by.iter().any(|f| c.contains_key(*f)))),
                "Update OneConnect on that device to use this"
            );
        }
        session
            .tx
            .try_send(Frame::Control(Control::GrantRequest {
                feature: feature.into(),
            }))
            .context("Device is busy or disconnected")?;
        Ok(())
    }
    pub(crate) fn receive_grant_request(
        &self,
        peer: &str,
        session: &Session,
        feature: &str,
    ) -> Result<()> {
        // A newer build may ask for a feature this one doesn't have: ignore it.
        if !GRANT_FEATURES.contains(&feature) {
            return Ok(());
        }
        let mut state = lock(&self.state);
        ensure!(
            state.sessions.get(peer).is_some_and(|s| s.id == session.id),
            "Stale device session"
        );
        let key = (peer.to_owned(), feature.to_owned());
        let allowed = state
            .trusted
            .get(peer)
            .is_some_and(|p| granted(&p.permissions).iter().any(|f| f == feature));
        let pending = state
            .snapshot
            .grant_requests
            .iter()
            .any(|r| r.peer_id == peer && r.feature == feature);
        let recent = state
            .grant_requested
            .get(&key)
            .is_some_and(|at| at.elapsed() < GRANT_REQUEST_INTERVAL);
        if allowed || pending || recent || state.snapshot.grant_requests.len() >= 32 {
            return Ok(());
        }
        state.quiet().grant_requested.insert(key, Instant::now());
        state.snapshot.grant_requests.push(GrantRequest {
            id: uuid::Uuid::new_v4().to_string(),
            peer_id: peer.into(),
            feature: feature.into(),
            requested_at: now(),
        });
        Ok(())
    }
    /// "Not now". Allowing goes through set_permission, which also clears it.
    pub fn dismiss_grant_request(&self, id: &str) -> Result<()> {
        let mut state = lock(&self.state);
        let before = state.snapshot.grant_requests.len();
        state.snapshot.grant_requests.retain(|r| r.id != id);
        ensure!(
            state.snapshot.grant_requests.len() < before,
            "Request already answered"
        );
        Ok(())
    }
    pub(crate) fn receive_receipt(&self, peer: &str, id: &str, delivery: &str) -> Result<()> {
        uuid::Uuid::parse_str(id)?;
        let mut state = lock(&self.state);
        let Some(message) = state
            .quiet()
            .snapshot
            .messages
            .iter_mut()
            .find(|m| m.id == id && m.peer_id == peer && m.direction == "send")
        else {
            return Ok(());
        };
        // Receipts only move forward: sent, delivered, opened.
        let rank = |value: Option<&str>| match value {
            Some("opened") => 2,
            Some("delivered") => 1,
            _ => 0,
        };
        if rank(Some(delivery)) > rank(message.delivery.as_deref()) {
            message.delivery = Some(delivery.into());
            state.touch();
        }
        Ok(())
    }
    /// Tell the sender that a received text or link was opened or copied.
    pub fn mark_opened(&self, message_id: &str) -> Result<()> {
        let peer = lock(&self.state)
            .snapshot
            .messages
            .iter()
            .find(|m| m.id == message_id && m.direction == "receive")
            .map(|m| m.peer_id.clone())
            .context("Message not found")?;
        if let Ok(session) = self.authorized_session(&peer) {
            let _ = session.tx.try_send(Frame::Control(Control::Opened {
                id: message_id.into(),
            }));
        }
        Ok(())
    }
    /// Measure the connection now; the result appears as the device's rttMs.
    pub fn test_connection(&self, peer: &str) -> Result<()> {
        let session = lock(&self.state)
            .sessions
            .get(peer)
            .cloned()
            .context("Device is offline")?;
        session.ping_now.notify_one();
        Ok(())
    }
    pub(crate) fn record_rtt(&self, peer: &str, session: &Session, elapsed: Duration) {
        let rtt = u32::try_from(elapsed.as_millis())
            .unwrap_or(u32::MAX)
            .max(1);
        let mut state = lock(&self.state);
        if !state.sessions.get(peer).is_some_and(|s| s.id == session.id) {
            return;
        }
        let Some(p) = state
            .quiet()
            .snapshot
            .peers
            .iter_mut()
            .find(|p| p.id == peer)
        else {
            return;
        };
        // Small jitter is not news; a visible change is.
        let changed = p
            .rtt_ms
            .is_none_or(|old| old.abs_diff(rtt) > 5 && old.abs_diff(rtt) * 5 > old);
        if changed {
            p.rtt_ms = Some(rtt);
            state.touch();
        }
    }
    /// Queue a goodbye on every session and wait, briefly, until each one
    /// has been written to its socket.
    pub(crate) fn say_goodbye(&self, reason: &str) {
        let sessions: Vec<_> = lock(&self.state)
            .sessions
            .values()
            .filter(|session| {
                session
                    .tx
                    .try_send(Frame::Control(Control::Bye {
                        reason: reason.into(),
                    }))
                    .is_ok()
            })
            .cloned()
            .collect();
        // Wait, briefly, for each goodbye to be written and for the device to
        // close its side after reading it. Closing first with its frames
        // unread would reset the connection, and Windows then drops the
        // goodbye before the device reads it.
        let deadline = Instant::now() + Duration::from_millis(500);
        while Instant::now() < deadline
            && sessions.iter().any(|s| {
                !s.bye_written.load(Ordering::SeqCst) || !s.reader_done.load(Ordering::SeqCst)
            })
        {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    /// The computer is about to sleep: say so, and close sessions that would
    /// not survive it. Devices show "Asleep" at once.
    pub fn going_to_sleep(&self) {
        self.say_goodbye("sleep");
        let sessions: Vec<_> = lock(&self.state).sessions.values().cloned().collect();
        for session in sessions {
            for handle in lock(&session.abort).drain(..) {
                handle.abort();
            }
            self.disconnect_session(&session.id);
        }
    }
    /// The network changed: announce again and dial known devices at once.
    pub fn network_changed(&self) {
        let _ = self.announce();
        self.beacon_now.notify_one();
        self.reconnect_now.notify_one();
    }

    /// Both devices dial offline trusted devices, with exponential backoff
    /// and every known address raced. Duplicate sessions are resolved when
    /// they register, the same way on both sides.
    pub(crate) fn start_reconnect(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let wake = self.reconnect_now.clone();
        let check = self.reconnect_check.clone();
        let limit = backoff_limit(&self.config.device_type);
        let task = self.runtime.spawn(async move {
            let mut backoff: HashMap<String, (tokio::time::Instant, Duration)> = HashMap::new();
            // Devices being dialed now, and those whose dial has just ended.
            let in_flight = Arc::new(Mutex::new(HashSet::<String>::new()));
            let finished = Arc::new(Mutex::new(Vec::<String>::new()));
            // Give discovery and incoming connections a moment after start.
            tokio::time::sleep(BACKOFF_START).await;
            loop {
                let Some(engine) = weak.upgrade() else { break };
                if engine.stopped.load(Ordering::SeqCst) {
                    break;
                }
                let candidates: Vec<(String, Vec<SocketAddr>)> = {
                    let state = lock(&engine.state);
                    state
                        .snapshot
                        .peers
                        .iter()
                        .filter(|p| {
                            !p.online
                                && state.trusted.get(&p.id).is_some_and(|t| t.paired)
                                && !state.sessions.contains_key(&p.id)
                        })
                        .map(|p| {
                            let mut addresses: Vec<SocketAddr> = std::iter::once(&p.address)
                                .chain(p.addresses.iter())
                                .filter_map(|a| a.parse().ok())
                                .collect();
                            addresses.dedup();
                            let mut unique = vec![];
                            for address in addresses {
                                if !unique.contains(&address) {
                                    unique.push(address);
                                }
                            }
                            (p.id.clone(), unique)
                        })
                        .filter(|(_, addresses)| !addresses.is_empty())
                        .collect()
                };
                backoff.retain(|peer, _| candidates.iter().any(|(id, _)| id == peer));
                let now = tokio::time::Instant::now();
                // The pause runs from the end of a dial: an address that
                // swallows packets takes the whole connect timeout.
                for peer in lock(&finished).drain(..) {
                    if let Some((due, delay)) = backoff.get_mut(&peer) {
                        // Up to 25% jitter keeps two devices from dialing in lockstep.
                        let jitter =
                            delay.mul_f64(f64::from(uuid::Uuid::new_v4().as_bytes()[0]) / 1020.0);
                        *due = now + *delay + jitter;
                        *delay = (*delay * 2).min(limit);
                    }
                }
                for (peer, addresses) in &candidates {
                    let (due, _) = backoff
                        .entry(peer.clone())
                        .or_insert((now, BACKOFF_START));
                    if *due > now {
                        continue;
                    }
                    {
                        let mut dialing = lock(&in_flight);
                        if dialing.len() >= MAX_DIALS || !dialing.insert(peer.clone()) {
                            continue;
                        }
                    }
                    let e = engine.clone();
                    let (dialing, finished, ended) =
                        (in_flight.clone(), finished.clone(), check.clone());
                    let peer = peer.clone();
                    let addresses = addresses.clone();
                    let runtime = engine.runtime.clone();
                    let task = runtime.spawn(async move {
                        let _ = e.clone().dial_known(&peer, &addresses).await;
                        lock(&dialing).remove(&peer);
                        lock(&finished).push(peer);
                        ended.notify_one();
                    });
                    engine.track_task(task.abort_handle());
                }
                // Only a device that can be dialed sets the next wake-up; the
                // end of a running dial wakes this loop itself.
                let next = {
                    let dialing = lock(&in_flight);
                    backoff
                        .iter()
                        .filter(|(peer, _)| {
                            dialing.len() < MAX_DIALS && !dialing.contains(peer.as_str())
                        })
                        .map(|(_, (due, _))| *due)
                        .min()
                };
                drop(engine);
                tokio::select! {
                    _ = wake.notified() => {
                        // An announcement or network change: try everyone now.
                        for (due, delay) in backoff.values_mut() {
                            *due = tokio::time::Instant::now();
                            *delay = BACKOFF_START;
                        }
                    }
                    // A link or a dial just ended: a device not yet waiting is
                    // dialed at once, without hurrying the others.
                    _ = check.notified() => {}
                    _ = async {
                        match next {
                            Some(due) => tokio::time::sleep_until(due.max(tokio::time::Instant::now() + Duration::from_millis(100))).await,
                            None => tokio::time::sleep(BACKOFF_LIMIT).await,
                        }
                    } => {}
                }
            }
        });
        self.track_task(task.abort_handle());
    }
    /// Race pinned TLS handshakes to each known address, 250 ms apart.
    async fn dial_known(self: Arc<Self>, peer: &str, addresses: &[SocketAddr]) -> Result<()> {
        let deadline = tokio::time::Instant::now() + CONNECT_TIMEOUT;
        let mut attempts = tokio::task::JoinSet::new();
        for (index, address) in addresses.iter().copied().enumerate() {
            let engine = self.clone();
            let peer = peer.to_owned();
            attempts.spawn(async move {
                tokio::time::sleep(ADDRESS_STAGGER * index as u32).await;
                engine
                    .dial_until(address, Some(&peer), deadline)
                    .await
                    .map(|stream| (stream, address))
            });
        }
        while let Some(result) = attempts.join_next().await {
            if let Ok(Ok((stream, address))) = result {
                attempts.abort_all();
                self.register_connection(stream, Link::Redial(address), deadline, None)
                    .await?;
                return Ok(());
            }
        }
        bail!("Device is unreachable")
    }

    /// UDP broadcast beacon: a fallback for networks that block multicast.
    /// Like discovery TXT records it is unauthenticated and only labels
    /// Nearby devices or prompts a pinned dial to a known one.
    pub(crate) fn start_beacon(self: &Arc<Self>) {
        if self
            .config
            .bind_address
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
        {
            return;
        }
        let Ok(socket) = std::net::UdpSocket::bind(("0.0.0.0", BEACON_PORT))
            .or_else(|_| std::net::UdpSocket::bind(("0.0.0.0", 0)))
        else {
            return;
        };
        let listening = socket.local_addr().is_ok_and(|a| a.port() == BEACON_PORT);
        if socket.set_broadcast(true).is_err() || socket.set_nonblocking(true).is_err() {
            return;
        }
        let Ok(socket) = self
            .runtime
            .block_on(async { tokio::net::UdpSocket::from_std(socket) })
        else {
            return;
        };
        let weak = Arc::downgrade(self);
        let wake = self.beacon_now.clone();
        let task = self.runtime.spawn(async move {
            let mut buffer = [0u8; 1024];
            let mut next = tokio::time::Instant::now();
            loop {
                tokio::select! {
                    _ = tokio::time::sleep_until(next) => {
                        let Some(engine) = weak.upgrade() else { break };
                        let _ = socket.send_to(&engine.beacon(), ("255.255.255.255", BEACON_PORT)).await;
                        next = tokio::time::Instant::now() + BEACON_INTERVAL;
                    }
                    _ = wake.notified() => next = tokio::time::Instant::now(),
                    received = socket.recv_from(&mut buffer), if listening => {
                        let Ok((length, from)) = received else { continue };
                        let Some(engine) = weak.upgrade() else { break };
                        engine.beacon_received(&buffer[..length], from);
                    }
                }
            }
        });
        self.track_task(task.abort_handle());
    }
    fn beacon(&self) -> Vec<u8> {
        let local = lock(&self.state).snapshot.local_device.clone();
        serde_json::to_vec(&serde_json::json!({
            "oneconnect": 1,
            "id": local.id,
            "name": local.name,
            "platform": local.platform,
            "type": local.device_type,
            "port": local.port,
        }))
        .unwrap_or_default()
    }
    pub(crate) fn beacon_received(&self, data: &[u8], from: SocketAddr) {
        let Ok(value) = serde_json::from_slice::<serde_json::Value>(data) else {
            return;
        };
        if value["oneconnect"] != 1 {
            return;
        }
        let (Some(id), Some(port)) = (
            value["id"].as_str(),
            value["port"].as_u64().and_then(|p| u16::try_from(p).ok()),
        ) else {
            return;
        };
        if port == 0 {
            return;
        }
        self.observe(
            id,
            value["name"].as_str().unwrap_or("Nearby device"),
            value["platform"].as_str().unwrap_or("unknown"),
            value["type"].as_str().unwrap_or("unknown"),
            SocketAddr::new(from.ip(), port),
        );
    }

    /// Readings expire even when nobody is asking for a snapshot.
    pub(crate) fn start_housekeeping(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        let task = self.runtime.spawn(async move {
            // Expired resume prefixes go at start and then hourly.
            let mut ticks = 0u32;
            loop {
                let Some(engine) = weak.upgrade() else { break };
                if ticks.is_multiple_of(360) {
                    engine.remove_partials(None);
                }
                ticks = ticks.wrapping_add(1);
                drop(engine);
                tokio::time::sleep(HOUSEKEEPING_INTERVAL).await;
                let Some(engine) = weak.upgrade() else { break };
                engine.expire_guest_window();
                let mut state = lock(&engine.state);
                if !state.pending_offers.is_empty() || !state.accepted_offers.is_empty() {
                    Self::expire_offers(&mut state);
                }
                if !state.folders_in.is_empty() {
                    Self::expire_folders(&mut state);
                }
                if state.snapshot.local_battery.is_some()
                    || !state.battery_received.is_empty()
                    || !state.snapshot.media.is_empty()
                {
                    Self::expire(&mut state);
                }
            }
        });
        self.track_task(task.abort_handle());
    }
}
