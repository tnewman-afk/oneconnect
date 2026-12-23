// SPDX-License-Identifier: GPL-3.0-only
//! Bluetooth (plan §14, Phase 4, 4.11): a fallback when two devices have no
//! IP path. The platforms open RFCOMM streams (Android listens with a
//! service record; PCs dial their OS-paired devices by its UUID) and hand
//! them here; the session runs over the same TLS, pinned identity and grants
//! as Wi‑Fi, but teaches no address. A Wi‑Fi session that comes back
//! replaces it. Large files wait for Wi‑Fi rather than crawl over Bluetooth.
#[cfg(test)]
#[path = "bluetooth_tests.rs"]
mod tests;
use super::*;

/// RFCOMM service UUID shared by every OneConnect build.
pub const BLUETOOTH_UUID: &str = "4f6e6543-6f6e-6e65-6374-000000000b7e";
/// Files above this size don't go over Bluetooth.
pub const BLUETOOTH_FILE_LIMIT: u64 = 32 * 1024 * 1024;

impl Engine {
    /// Run a session over a Bluetooth stream the platform opened. `dialed`
    /// means this device connected (it speaks first, as a TLS client).
    pub fn attach_bluetooth<IO: SessionIo>(self: &Arc<Self>, io: IO, dialed: bool) {
        self.attach_bluetooth_attempt(io, dialed, None);
    }

    /// A locally initiated pairing attempt can select its own code even when
    /// other devices connect at the same time. The ID never leaves this host.
    pub fn attach_bluetooth_attempt<IO: SessionIo>(
        self: &Arc<Self>,
        io: IO,
        dialed: bool,
        attempt: Option<uuid::Uuid>,
    ) {
        if self.stopped.load(Ordering::SeqCst) {
            return;
        }
        let e = self.clone();
        let task = self.runtime.spawn(async move {
            let stream = if dialed {
                let connector = TlsConnector::from(e.identity.client()?);
                let name = rustls::pki_types::ServerName::try_from("oneconnect.local")?;
                TlsStream::Client(
                    tokio::time::timeout(Duration::from_secs(15), connector.connect(name, io))
                        .await??,
                )
            } else {
                let acceptor = TlsAcceptor::from(e.identity.server()?);
                TlsStream::Server(
                    tokio::time::timeout(Duration::from_secs(15), acceptor.accept(io)).await??,
                )
            };
            e.run_session(
                stream,
                Link::Bluetooth(attempt.filter(|_| dialed)),
                None,
                None,
            )
            .await
        });
        self.track_task(task.abort_handle());
    }

    /// For platforms whose Bluetooth sockets live outside Rust (Android): a
    /// one-time loopback port and token. The platform connects, writes the
    /// token, then copies bytes between it and the Bluetooth socket. Anything
    /// else that connects first, or sends the wrong token, is dropped.
    pub fn bluetooth_bridge(self: &Arc<Self>, dialed: bool) -> Result<(u16, String)> {
        self.bluetooth_bridge_attempt(dialed, None)
    }
    pub fn bluetooth_bridge_attempt(
        self: &Arc<Self>,
        dialed: bool,
        attempt: Option<uuid::Uuid>,
    ) -> Result<(u16, String)> {
        let listener = self
            .runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))?;
        let port = listener.local_addr()?.port();
        let mut token = [0u8; 32];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut token)
            .map_err(|_| anyhow::anyhow!("No secure random source"))?;
        let text = hex::encode(token);
        let e = self.clone();
        let task = self.runtime.spawn(async move {
            let deadline = tokio::time::Instant::now() + Duration::from_secs(15);
            while let Ok(Ok((mut stream, from))) =
                tokio::time::timeout_at(deadline, listener.accept()).await
            {
                if !from.ip().is_loopback() {
                    continue;
                }
                let mut given = [0u8; 32];
                let read =
                    tokio::time::timeout(Duration::from_secs(3), stream.read_exact(&mut given))
                        .await;
                if matches!(read, Ok(Ok(_)))
                    && bool::from(subtle::ConstantTimeEq::ct_eq(&given[..], &token[..]))
                {
                    e.attach_bluetooth_attempt(stream, dialed, attempt);
                    return;
                }
            }
        });
        self.track_task(task.abort_handle());
        Ok((port, text))
    }

    /// Whether Bluetooth stays connected beside Wi‑Fi, ready to take over the
    /// moment Wi‑Fi drops (on by default). Off ends every standby link now.
    pub fn set_dual_links(&self, on: bool) {
        self.dual_links.store(on, Ordering::SeqCst);
        if !on {
            let standby: Vec<_> = lock(&self.state).standby.drain().map(|(_, s)| s).collect();
            for session in standby {
                for handle in lock(&session.abort).drain(..) {
                    handle.abort();
                }
            }
        }
    }
    pub fn dual_links(&self) -> bool {
        self.dual_links.load(Ordering::SeqCst)
    }

    /// Large files wait for Wi‑Fi instead of going over a Bluetooth session.
    pub(crate) fn check_bluetooth_size(&self, peer: &str, size: u64) -> Result<()> {
        let over_bluetooth = lock(&self.state)
            .snapshot
            .peers
            .iter()
            .any(|p| p.id == peer && p.via.as_deref() == Some("bluetooth"));
        ensure!(
            !over_bluetooth || size <= BLUETOOTH_FILE_LIMIT,
            "Large files wait until the device is on the same Wi‑Fi; it's connected over Bluetooth"
        );
        Ok(())
    }
}
