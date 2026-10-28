// SPDX-License-Identifier: GPL-3.0-only
//! Linux keeps the device key in a private file sealed with a key held by the
//! Secret Service (GNOME Keyring, KWallet), the way Windows seals it with DPAPI.
//! Without a Secret Service (a headless session) the file stays as it always
//! was: readable by this user only. An older plain key is sealed on next start.
use anyhow::{ensure, Result};
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, CHACHA20_POLY1305, NONCE_LEN};
use ring::rand::{SecureRandom, SystemRandom};

const SEALED: &[u8] = b"OCSS1\0";
const AAD: &[u8] = b"oneconnect device key";

pub(crate) fn is_sealed(stored: &[u8]) -> bool {
    stored.starts_with(SEALED)
}

pub(crate) fn seal(wrapping: &[u8; 32], secret: &[u8]) -> Result<Vec<u8>> {
    let key = LessSafeKey::new(
        UnboundKey::new(&CHACHA20_POLY1305, wrapping)
            .map_err(|_| anyhow::anyhow!("Seal device key"))?,
    );
    let mut nonce = [0u8; NONCE_LEN];
    SystemRandom::new()
        .fill(&mut nonce)
        .map_err(|_| anyhow::anyhow!("Seal device key"))?;
    let mut sealed = secret.to_vec();
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::from(AAD),
        &mut sealed,
    )
    .map_err(|_| anyhow::anyhow!("Seal device key"))?;
    Ok([SEALED, &nonce, &sealed].concat())
}

pub(crate) fn open(wrapping: &[u8; 32], stored: &[u8]) -> Result<Vec<u8>> {
    ensure!(is_sealed(stored), "Device key is not sealed");
    let rest = &stored[SEALED.len()..];
    ensure!(rest.len() > NONCE_LEN, "Device key is damaged");
    let (nonce, sealed) = rest.split_at(NONCE_LEN);
    let key = LessSafeKey::new(
        UnboundKey::new(&CHACHA20_POLY1305, wrapping)
            .map_err(|_| anyhow::anyhow!("Open device key"))?,
    );
    let mut buffer = sealed.to_vec();
    let plain = key
        .open_in_place(
            Nonce::try_assume_unique_for_key(nonce)
                .map_err(|_| anyhow::anyhow!("Device key is damaged"))?,
            Aad::from(AAD),
            &mut buffer,
        )
        .map_err(|_| anyhow::anyhow!("Device key does not match this keyring"))?;
    Ok(plain.to_vec())
}

/// The wrapping key for one storage folder, from the Secret Service. With
/// `create`, a missing key is made. `Ok(None)`: no Secret Service here.
#[cfg(target_os = "linux")]
pub(crate) fn wrapping_key(dir: &std::path::Path, create: bool) -> Result<Option<[u8; 32]>> {
    use anyhow::Context;
    use secret_service::{blocking::SecretService, EncryptionType};
    use std::collections::HashMap;

    if !secret_service_present() {
        return Ok(None);
    }
    let Ok(service) = SecretService::connect(EncryptionType::Dh) else {
        return Ok(None);
    };
    let storage = crate::security::fingerprint(dir.to_string_lossy().as_bytes());
    let attributes = HashMap::from([
        ("application", "oneconnect"),
        ("purpose", "device-key"),
        ("storage", storage.as_str()),
    ]);
    let found = service
        .search_items(attributes.clone())
        .context("Search the keyring for the device key")?;
    if let Some(item) = found.unlocked.iter().chain(found.locked.iter()).next() {
        item.ensure_unlocked()
            .context("Unlock your keyring so OneConnect can use its device key")?;
        let secret = item
            .get_secret()
            .context("Read the device key from the keyring")?;
        let key: [u8; 32] = secret
            .as_slice()
            .try_into()
            .ok()
            .context("The keyring's OneConnect entry is damaged")?;
        return Ok(Some(key));
    }
    if !create {
        return Ok(None);
    }
    let mut key = [0u8; 32];
    SystemRandom::new()
        .fill(&mut key)
        .map_err(|_| anyhow::anyhow!("Create device key protection"))?;
    let collection = service
        .get_default_collection()
        .context("Open the default keyring")?;
    collection
        .ensure_unlocked()
        .context("Unlock your keyring so OneConnect can protect its device key")?;
    collection
        .create_item(
            "OneConnect device key",
            attributes,
            &key,
            true,
            "application/octet-stream",
        )
        .context("Save the device key protection in the keyring")?;
    Ok(Some(key))
}

/// Running or startable by D-Bus activation. Checked first, because asking an
/// absent service waits for the bus timeout.
#[cfg(target_os = "linux")]
fn secret_service_present() -> bool {
    let Ok(connection) = zbus::blocking::Connection::session() else {
        return false;
    };
    let Ok(bus) = zbus::blocking::fdo::DBusProxy::new(&connection) else {
        return false;
    };
    let Ok(name) = zbus::names::BusName::try_from("org.freedesktop.secrets") else {
        return false;
    };
    bus.name_has_owner(name).unwrap_or(false)
        || bus.list_activatable_names().is_ok_and(|names| {
            names
                .iter()
                .any(|known| known.as_str() == "org.freedesktop.secrets")
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sealed_keys_open_only_with_their_wrapping_key_and_are_never_plain() {
        let wrapping = [7u8; 32];
        let secret = b"pkcs8 device key bytes";
        let sealed = seal(&wrapping, secret).unwrap();
        assert!(is_sealed(&sealed));
        assert!(!sealed.windows(secret.len()).any(|window| window == secret));
        assert_eq!(open(&wrapping, &sealed).unwrap(), secret);
        assert!(open(&[8u8; 32], &sealed).is_err());
        let mut tampered = sealed.clone();
        *tampered.last_mut().unwrap() ^= 1;
        assert!(open(&wrapping, &tampered).is_err());
        assert!(open(&wrapping, &sealed[..SEALED.len() + NONCE_LEN]).is_err());
        // Two seals of one key differ: each has its own nonce.
        assert_ne!(seal(&wrapping, secret).unwrap(), sealed);
        assert!(!is_sealed(secret));
    }

    /// Writes to the session's real keyring, so it runs only when asked, in a
    /// throwaway session: `ONECONNECT_KEYRING_TEST=1 dbus-run-session -- …`.
    #[cfg(target_os = "linux")]
    #[test]
    fn identity_keys_are_sealed_in_the_secret_service_and_old_plain_keys_migrate() {
        if std::env::var_os("ONECONNECT_KEYRING_TEST").is_none() {
            return;
        }
        assert!(
            secret_service_present(),
            "Start a Secret Service for this test"
        );
        let fresh = tempfile::tempdir().unwrap();
        let first = crate::security::Identity::load(fresh.path()).unwrap();
        assert!(is_sealed(
            &std::fs::read(fresh.path().join("identity.key")).unwrap()
        ));
        let again = crate::security::Identity::load(fresh.path()).unwrap();
        assert_eq!((first.id, first.key), (again.id, again.key));

        let legacy = tempfile::tempdir().unwrap();
        let material = crate::security::create_identity().unwrap();
        crate::security::secure_directory(legacy.path()).unwrap();
        std::fs::write(
            legacy.path().join("identity.der"),
            &material.certificate_der,
        )
        .unwrap();
        std::fs::write(
            legacy.path().join("identity.key"),
            &material.private_key_pkcs8,
        )
        .unwrap();
        let migrated = crate::security::Identity::load(legacy.path()).unwrap();
        assert_eq!(migrated.key, material.private_key_pkcs8);
        assert_eq!(
            migrated.id,
            crate::security::fingerprint(&material.certificate_der)
        );
        assert!(is_sealed(
            &std::fs::read(legacy.path().join("identity.key")).unwrap()
        ));
        assert_eq!(
            crate::security::Identity::load(legacy.path()).unwrap().id,
            migrated.id
        );
    }
}
