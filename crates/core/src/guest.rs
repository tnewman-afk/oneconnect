// SPDX-License-Identifier: GPL-3.0-only
//! Guest sharing (plan §14, Phase 4, 4.10): "Receive from anyone nearby for
//! 10 minutes". The receiver opens a window; a device that isn't paired may
//! then send files as a guest. A guest session is never trusted: it creates
//! no pairing request or trust record, holds no grants, and may only offer
//! files, each of which the person accepts or declines. Anything else ends
//! it, and closing or expiring the window ends every guest session.
//!
//! The sender doesn't register a session: one short connection offers the
//! file, waits for the answer, sends it and leaves.
use super::*;

pub(crate) const GUEST_WINDOW: Duration = Duration::from_secs(600);
/// A device that doesn't take guests closes the connection before answering.
const REFUSED: &str = "The device isn’t receiving from guests right now, or closed the connection";

impl Engine {
    /// Lets devices that aren't paired send files here, each asked about,
    /// until the window ends or is closed.
    pub fn open_guest_window(&self) -> Result<()> {
        ensure!(
            !self.stopped.load(Ordering::SeqCst),
            "OneConnect is stopped"
        );
        let mut state = lock(&self.state);
        if Self::guest_deadline(&state).is_some() {
            return Ok(());
        }
        if state.guest_until.is_some() {
            Self::close_guests(&mut state);
        }
        state.guest_until = Some(Instant::now() + GUEST_WINDOW);
        state.snapshot.guest_until = Some(now() + GUEST_WINDOW.as_secs());
        Ok(())
    }
    /// Ends the window and every guest session, with what guests offered.
    pub fn close_guest_window(&self) {
        Self::close_guests(&mut lock(&self.state));
    }
    fn close_guests(state: &mut State) {
        state.guest_until = None;
        state.snapshot.guest_until = None;
        let guests: Vec<(String, Arc<Session>)> = state
            .sessions
            .iter()
            .filter(|(_, s)| s.guest.load(Ordering::SeqCst))
            .map(|(id, s)| (id.clone(), s.clone()))
            .collect();
        for (peer, session) in guests {
            Self::clear_offers(state, &peer);
            for h in lock(&session.abort).drain(..) {
                h.abort();
            }
        }
    }
    pub(crate) fn guest_deadline(state: &State) -> Option<Instant> {
        state.guest_until.filter(|until| *until > Instant::now())
    }
    /// Housekeeping: a window that ran out closes like one the person closed.
    pub(crate) fn expire_guest_window(&self) {
        let mut state = lock(&self.state);
        if state
            .guest_until
            .is_some_and(|until| until <= Instant::now())
        {
            Self::close_guests(&mut state);
        }
    }
    pub(crate) fn current_guest(state: &State, peer: &str, session: &Arc<Session>) -> bool {
        session.guest.load(Ordering::SeqCst)
            && Self::guest_deadline(state) == Some(session.pairing_deadline)
            && state
                .sessions
                .get(peer)
                .is_some_and(|s| Arc::ptr_eq(s, session))
    }
    /// What a guest session may send once connected.
    pub(crate) fn guest_frame(frame: &Frame) -> bool {
        matches!(
            frame,
            Frame::Chunk { .. }
                | Frame::Control(
                    Control::FileOffer { .. }
                        | Control::FileEnd { .. }
                        | Control::Cancel { .. }
                        | Control::Ping { .. }
                        | Control::Pong { .. }
                        | Control::Bye { .. }
                )
        )
    }

    /// Sends one file to a device that is receiving from guests, without
    /// pairing. The person there accepts or declines it.
    pub fn send_as_guest(self: &Arc<Self>, address: &str, path: &Path) -> Result<String> {
        let address: SocketAddr = address
            .parse()
            .context("Enter an address such as 192.168.1.20:53317")?;
        let metadata = std::fs::metadata(path).context("Read selected file")?;
        ensure!(metadata.is_file(), "Select a regular file");
        ensure!(
            metadata.len() <= protocol::MAX_FILE_SIZE,
            "File exceeds the 10 GiB transfer limit"
        );
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("File name must be valid Unicode")?
            .to_string();
        protocol::validate_file_name(&name)?;
        let id = uuid::Uuid::new_v4();
        self.add_transfer(Transfer {
            id: id.to_string(),
            peer_id: String::new(),
            file_name: name.clone(),
            total_bytes: metadata.len(),
            transferred_bytes: 0,
            direction: "send".into(),
            status: "hashing".into(),
            error: None,
            started_at: now(),
            folder: None,
        })?;
        let e = self.clone();
        let path = path.to_path_buf();
        let size = metadata.len();
        let task = self.runtime.spawn(async move {
            // This connection is separate from paired sessions. Dropping it
            // also withdraws an offer while the other person is deciding.
            let id_text = id.to_string();
            let mut changes = e.state.changes.subscribe();
            let cancelled = async {
                while e.transfer_status(&id_text) != "cancelled" && changes.changed().await.is_ok() {}
            };
            let result = tokio::select! {
                _ = cancelled => return,
                result = tokio::time::timeout(GUEST_WINDOW, e.guest_send(address, id, &path, &name, size)) =>
                    result.context("Guest transfer timed out").and_then(|result| result),
            };
            if let Err(err) = result {
                e.update_transfer(&id_text, "failed", None, Some(err.to_string()));
            }
        });
        self.track_task(task.abort_handle());
        Ok(id.to_string())
    }
    /// Connects as a guest: the receiver's identity, and the stream.
    pub(crate) async fn guest_handshake(
        &self,
        address: SocketAddr,
    ) -> Result<(String, tokio_rustls::client::TlsStream<TcpStream>)> {
        let deadline = tokio::time::Instant::now() + CONNECT_TIMEOUT;
        let mut stream = self.dial_until(address, None, deadline).await?;
        let local = self.snapshot().local_device;
        protocol::write_frame(
            &mut stream,
            Frame::Control(Control::Hello {
                version: protocol::VERSION,
                id: local.id.clone(),
                name: local.name.clone(),
                platform: local.platform,
                device_type: local.device_type,
                port: local.port,
                paired: false,
                invitation: None,
                guest: true,
            }),
        )
        .await?;
        let hello = tokio::time::timeout_at(deadline, protocol::read_frame(&mut stream))
            .await
            .context("The device didn’t answer")?
            .context("The device isn’t receiving from guests right now")?;
        let Frame::Control(Control::Hello { version, id, .. }) = hello else {
            bail!("Expected device identity");
        };
        ensure!(version == protocol::VERSION, "Unsupported protocol version");
        let certificate = stream
            .get_ref()
            .1
            .peer_certificates()
            .and_then(|c| c.first())
            .context("Missing peer identity")?;
        ensure!(
            fingerprint(certificate.as_ref()) == id,
            "Device identity does not match its certificate"
        );
        Ok((id, stream))
    }
    async fn guest_send(
        &self,
        address: SocketAddr,
        id: uuid::Uuid,
        path: &Path,
        name: &str,
        size: u64,
    ) -> Result<()> {
        let id_text = id.to_string();
        let hash = resume::hash_file(path).await?;
        let (peer, mut stream) = self.guest_handshake(address).await?;
        if let Some(t) = lock(&self.state)
            .snapshot
            .transfers
            .iter_mut()
            .find(|t| t.id == id_text)
        {
            t.peer_id = peer;
        }
        self.update_transfer(&id_text, "queued", None, None);
        protocol::write_frame(
            &mut stream,
            Frame::Control(Control::FileOffer {
                id: id_text.clone(),
                name: name.into(),
                size,
                sha256: hash,
            }),
        )
        .await
        .context(REFUSED)?;
        // The person there decides; meanwhile answer the device's pings.
        let decided = tokio::time::Instant::now() + offers::OFFER_WAIT;
        loop {
            ensure!(
                self.transfer_status(&id_text) != "cancelled",
                "Transfer cancelled"
            );
            let frame = tokio::time::timeout_at(decided, protocol::read_frame(&mut stream))
                .await
                .context("Receiving device did not accept this file")?
                .context(REFUSED)?;
            match frame {
                Frame::Control(Control::Ping { nonce }) => {
                    protocol::write_frame(&mut stream, Frame::Control(Control::Pong { nonce }))
                        .await
                        .context(REFUSED)?;
                }
                Frame::Control(Control::FileWaiting { id }) if id == id_text => {
                    self.update_transfer(&id_text, "waiting", None, None);
                }
                Frame::Control(Control::FileAccept { id }) if id == id_text => break,
                Frame::Control(Control::FileResult { id, error, .. }) if id == id_text => {
                    bail!(
                        "{}",
                        match error.as_deref() {
                            Some(offers::OFFER_UNANSWERED) => offers::OFFER_UNANSWERED,
                            _ => offers::OFFER_DECLINED,
                        }
                    );
                }
                _ => {}
            }
        }
        self.update_transfer(&id_text, "sending", Some(0), None);
        let mut file = tokio::fs::File::open(path).await?;
        let mut buffer = vec![0; protocol::CHUNK_SIZE];
        let mut sent = 0;
        loop {
            ensure!(
                self.transfer_status(&id_text) == "sending",
                "Transfer stopped"
            );
            let n = file.read(&mut buffer).await?;
            if n == 0 {
                break;
            }
            sent += n as u64;
            ensure!(sent <= size, "Selected file changed during transfer");
            protocol::write_frame(
                &mut stream,
                Frame::Chunk {
                    id,
                    data: buffer[..n].to_vec(),
                },
            )
            .await?;
            self.update_transfer(&id_text, "sending", Some(sent), None);
        }
        ensure!(sent == size, "Selected file changed during transfer");
        protocol::write_frame(
            &mut stream,
            Frame::Control(Control::FileEnd {
                id: id_text.clone(),
            }),
        )
        .await?;
        let confirmed = tokio::time::Instant::now() + Duration::from_secs(30);
        loop {
            let frame = tokio::time::timeout_at(confirmed, protocol::read_frame(&mut stream))
                .await
                .context("Receiving device did not confirm this file")??;
            match frame {
                Frame::Control(Control::Ping { nonce }) => {
                    protocol::write_frame(&mut stream, Frame::Control(Control::Pong { nonce }))
                        .await?;
                }
                Frame::Control(Control::FileResult { id, ok, .. }) if id == id_text => {
                    ensure!(ok, "Receiving device could not verify or save the file");
                    break;
                }
                _ => {}
            }
        }
        self.update_transfer(&id_text, "complete", Some(size), None);
        let _ = protocol::write_frame(
            &mut stream,
            Frame::Control(Control::Bye {
                reason: "quit".into(),
            }),
        )
        .await;
        let _ = stream.shutdown().await;
        Ok(())
    }
}
