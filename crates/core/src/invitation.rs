// SPDX-License-Identifier: GPL-3.0-only
//! Bounded, single-use pairing invitations. Tokens never enter snapshots/trust.
#[cfg(test)]
#[path = "invitation_tests.rs"]
mod tests;
use super::*;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde::{Deserialize, Serialize};
use std::net::SocketAddrV4;
use subtle::ConstantTimeEq;

pub const INVITATION_PREFIX: &str = "oneconnect://pair/v1#";
pub const MAX_INVITATION_BYTES: usize = 2048;
const INVITATION_LIFETIME: Duration = Duration::from_secs(120);

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Invitation {
    pub issuer: String,
    pub id: String,
    pub secret: String,
    pub endpoints: Vec<String>,
    pub expires_at: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct InvitationClaim {
    pub id: String,
    pub secret: String,
}
impl std::fmt::Debug for InvitationClaim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("InvitationClaim([redacted])")
    }
}

pub(crate) struct InvitationRecord {
    id: String,
    secret_hash: [u8; 32],
    deadline: Instant,
}

/// Returned only to explicit creation, never via the general device snapshot.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingInvitation {
    pub id: String,
    pub payload: String,
    pub modules: Vec<String>,
    pub expires_in_seconds: u64,
}

fn lower_hex(text: &str, length: usize) -> bool {
    text.len() == length
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn endpoint(text: &str) -> Result<SocketAddrV4> {
    let address: SocketAddrV4 = text.parse().context("Invalid invitation address")?;
    let ip = address.ip();
    ensure!(
        address.port() != 0
            && address.to_string() == text
            && ip.octets()[0] != 0
            && ip.octets()[0] < 224
            && !ip.is_loopback()
            && !ip.is_link_local()
            && !ip.is_broadcast(),
        "Invalid invitation address"
    );
    Ok(address)
}

impl Invitation {
    pub(crate) fn parse(payload: &str) -> Result<Self> {
        // Report only fixed messages: parser errors must not echo a token.
        let invalid = || anyhow::anyhow!("That is not a valid OneConnect pairing code");
        ensure!(
            payload.len() <= MAX_INVITATION_BYTES,
            "Pairing code is too large"
        );
        let encoded = payload
            .strip_prefix(INVITATION_PREFIX)
            .ok_or_else(invalid)?;
        let bytes = URL_SAFE_NO_PAD.decode(encoded).map_err(|_| invalid())?;
        ensure!(
            URL_SAFE_NO_PAD.encode(&bytes) == encoded,
            "Invalid pairing code encoding"
        );
        let invitation: Self = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
        ensure!(
            lower_hex(&invitation.issuer, 64)
                && lower_hex(&invitation.id, 32)
                && lower_hex(&invitation.secret, 64)
                && invitation.expires_at > 0,
            "Invalid pairing code"
        );
        ensure!(
            (1..=4).contains(&invitation.endpoints.len()),
            "Invalid pairing addresses"
        );
        let mut seen = HashSet::new();
        for value in &invitation.endpoints {
            endpoint(value)?;
            ensure!(seen.insert(value), "Duplicate pairing address");
        }
        Ok(invitation)
    }

    pub(crate) fn claim(&self) -> InvitationClaim {
        InvitationClaim {
            id: self.id.clone(),
            secret: self.secret.clone(),
        }
    }
}

impl Engine {
    pub fn create_pairing_invitation(&self, endpoints: Vec<String>) -> Result<PairingInvitation> {
        ensure!(
            !self.stopped.load(Ordering::SeqCst),
            "OneConnect is stopped"
        );
        ensure!(
            (1..=4).contains(&endpoints.len()),
            "Choose one to four connection addresses"
        );
        let mut seen = HashSet::new();
        for value in &endpoints {
            let address = endpoint(value)?;
            ensure!(
                address.port() == self.snapshot().local_device.port,
                "Connection port changed"
            );
            ensure!(seen.insert(value), "Duplicate pairing address");
        }
        let provider = rustls::crypto::ring::default_provider();
        let mut secret = [0u8; 32];
        provider
            .secure_random
            .fill(&mut secret)
            .map_err(|_| anyhow::anyhow!("Could not create pairing code"))?;
        let id = uuid::Uuid::new_v4().simple().to_string();
        let invitation = Invitation {
            issuer: self.identity.id.clone(),
            id: id.clone(),
            secret: hex::encode(secret),
            endpoints,
            expires_at: now().saturating_add(INVITATION_LIFETIME.as_secs()),
        };
        let payload = format!(
            "{INVITATION_PREFIX}{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&invitation)?)
        );
        ensure!(
            payload.len() <= MAX_INVITATION_BYTES,
            "Pairing code is too large"
        );
        let code =
            qrcode::QrCode::with_error_correction_level(payload.as_bytes(), qrcode::EcLevel::M)
                .context("Could not draw pairing code")?;
        let width = code.width();
        ensure!(width <= 129, "Pairing code is too large to display");
        let modules = code
            .to_colors()
            .chunks(width)
            .map(|row| {
                row.iter()
                    .map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' })
                    .collect()
            })
            .collect();
        let mut state = lock(&self.state);
        ensure!(
            !self.stopped.load(Ordering::SeqCst),
            "OneConnect is stopped"
        );
        let old_session = Self::invalidate_invitation_match(&mut state, None);
        state.invitation = Some(InvitationRecord {
            id: id.clone(),
            secret_hash: Sha256::digest(secret).into(),
            deadline: Instant::now() + INVITATION_LIFETIME,
        });
        state.snapshot.invitation_match = None;
        drop(state);
        if let Some(session) = old_session {
            self.close_invitation_session(session);
        }
        Ok(PairingInvitation {
            id,
            payload,
            modules,
            expires_in_seconds: INVITATION_LIFETIME.as_secs(),
        })
    }

    pub fn revoke_pairing_invitation(&self, id: &str) {
        let mut state = lock(&self.state);
        if state
            .invitation
            .as_ref()
            .is_some_and(|value| value.id == id)
        {
            state.invitation = None;
        }
        let pending = Self::invalidate_invitation_match(&mut state, Some(id));
        drop(state);
        if let Some(session) = pending {
            self.close_invitation_session(session);
        }
    }

    fn invalidate_invitation_match(state: &mut State, id: Option<&str>) -> Option<Arc<Session>> {
        let matched = state.snapshot.invitation_match.as_ref()?;
        if id.is_some_and(|id| id != matched.invitation_id) {
            return None;
        }
        let peer = matched.peer_id.clone();
        let session = state
            .sessions
            .get(&peer)
            .filter(|session| {
                session.id == matched.session_id && !session.authorized.load(Ordering::SeqCst)
            })?
            .clone();
        Self::invalidate_pairing(state, &peer, &session);
        state.snapshot.invitation_match = None;
        Some(session)
    }

    fn close_invitation_session(&self, session: Arc<Session>) {
        let _ = session.tx.try_send(Frame::Control(Control::PairReject {
            session: session.id.clone(),
        }));
        for handle in lock(&session.abort).drain(..) {
            handle.abort();
        }
        self.disconnect_session(&session.id);
    }

    pub fn connect_pairing_invitation(self: &Arc<Self>, payload: &str) -> Result<ConnectReceipt> {
        let invitation = Invitation::parse(payload)?;
        ensure!(
            invitation.issuer != self.identity.id,
            "This pairing code belongs to this device"
        );
        self.runtime
            .block_on(self.clone().connect_invitation(invitation))
    }

    async fn connect_invitation(self: Arc<Self>, invitation: Invitation) -> Result<ConnectReceipt> {
        let deadline = tokio::time::Instant::now() + CONNECT_TIMEOUT;
        // Race only pinned TLS handshakes. Exactly one winner may send Hello
        // and its single-use claim; losing sockets never receive the secret.
        let mut candidates = tokio::task::JoinSet::new();
        for address in &invitation.endpoints {
            let address: SocketAddr = address.parse().context("Invalid pairing address")?;
            let engine = self.clone();
            let issuer = invitation.issuer.clone();
            candidates.spawn(async move {
                engine
                    .dial_until(address, Some(&issuer), deadline)
                    .await
                    .map(|stream| (stream, address))
            });
        }
        while let Some(result) = candidates.join_next().await {
            if let Ok(Ok((stream, address))) = result {
                candidates.abort_all();
                let receipt = self
                    .clone()
                    .register_connection(
                        stream,
                        Link::Ip(address),
                        deadline,
                        Some(invitation.claim()),
                    )
                    .await?;
                // The receipt exists only after the issuer acknowledged the
                // one-time secret over a connection pinned to the identity in
                // the code, so scanning it is this side's consent. The device
                // that showed the code still approves the named device.
                if let Some(request) = &receipt.pairing_request_id {
                    self.approve_pairing(request)?;
                }
                return Ok(receipt);
            }
        }
        bail!("Couldn’t reach the device in this code. Keep both devices connected and try a new code.")
    }

    pub(crate) fn consume_invitation(state: &mut State, claim: &InvitationClaim) -> Result<String> {
        ensure!(
            lower_hex(&claim.id, 32) && lower_hex(&claim.secret, 64),
            "Pairing code is unavailable. Ask for a new code."
        );
        let stored = state
            .invitation
            .as_ref()
            .context("Pairing code is unavailable. Ask for a new code.")?;
        let supplied: [u8; 32] = Sha256::digest(hex::decode(&claim.secret)?).into();
        ensure!(
            stored.id == claim.id
                && Instant::now() < stored.deadline
                && bool::from(stored.secret_hash.ct_eq(&supplied)),
            "Pairing code is unavailable. Ask for a new code."
        );
        let id = stored.id.clone();
        state.invitation = None;
        Ok(id)
    }
}
