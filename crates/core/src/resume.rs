// SPDX-License-Identifier: GPL-3.0-only
//! Resumable file transfers (plan §14, Phase 4, 4.2). With a device that
//! lists `files.resume`, a file interrupted by a disconnect keeps its verified
//! prefix on the receiver, and the sender offers it again when the device
//! returns. The receiver answers `FileResume` with the bytes it already has,
//! and the whole file is hashed again before it is published.
use super::*;

/// How long a sender waits for its device to return before giving up.
pub(crate) const RESUME_WINDOW: Duration = Duration::from_secs(600);
/// Kept prefixes older than this are removed.
const PARTIAL_LIFETIME: Duration = Duration::from_secs(7 * 86_400);
const PARTIAL_PREFIX: &str = ".oneconnect-resume-";

/// A partial file's place, fixed by sender and content so an offer of the
/// same file finds it again. The sender's id prefix lets forgetting it clean up.
pub(crate) fn partial_path(dir: &Path, peer: &str, sha256: &str, size: u64) -> PathBuf {
    let key = hex::encode(Sha256::digest(format!("{sha256}:{size}").as_bytes()));
    dir.join(format!(
        "{PARTIAL_PREFIX}{}-{}.part",
        &peer[..peer.len().min(16)],
        &key[..32]
    ))
}

pub(crate) async fn hash_file(path: &Path) -> Result<String> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0; protocol::CHUNK_SIZE];
    loop {
        let n = file.read(&mut buffer).await?;
        if n == 0 {
            return Ok(hex::encode(hasher.finalize()));
        }
        hasher.update(&buffer[..n]);
    }
}

/// The files a session is receiving. When the session ends, files from a
/// device that can resume keep what arrived; everything else is removed.
#[derive(Default)]
pub(crate) struct IncomingFiles(HashMap<String, Incoming>);
impl std::ops::Deref for IncomingFiles {
    type Target = HashMap<String, Incoming>;
    fn deref(&self) -> &Self::Target {
        &self.0
    }
}
impl std::ops::DerefMut for IncomingFiles {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.0
    }
}
impl Drop for IncomingFiles {
    fn drop(&mut self) {
        for file in self.0.values_mut() {
            file.keep = file.resumable;
        }
    }
}

impl Engine {
    /// Opens the temporary file for an accepted offer. A device that can
    /// resume gets a fixed path; with `resume`, bytes already there are kept.
    pub(crate) fn open_incoming(
        &self,
        resumable_from: Option<&str>,
        resume: bool,
        name: &str,
        size: u64,
        sha256: &str,
    ) -> Result<Incoming> {
        let dir = &self.config.receive_dir;
        let (temp, resumable) = match resumable_from {
            Some(peer) => (partial_path(dir, peer, sha256, size), true),
            None => (
                dir.join(format!(".oneconnect-{}.part", uuid::Uuid::new_v4())),
                false,
            ),
        };
        let kept = if resumable && resume {
            std::fs::metadata(&temp)
                .ok()
                .filter(|m| m.is_file() && m.len() <= size)
                .map_or(0, |m| m.len())
        } else {
            0
        };
        let mut options = std::fs::OpenOptions::new();
        options.write(true);
        if kept > 0 {
            options.append(true);
        } else if resumable {
            options.create(true).truncate(true);
        } else {
            options.create_new(true);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let file = options.open(&temp)?;
        Ok(Incoming {
            file: tokio::fs::File::from_std(file),
            temp,
            name: name.into(),
            size,
            bytes: kept,
            expected_hash: sha256.into(),
            hasher: Sha256::new(),
            resumed: kept > 0,
            resumable,
            keep: false,
            place: None,
        })
    }
    pub(crate) fn peer_lists(&self, peer: &str, feature: &str) -> bool {
        lock(&self.state).snapshot.peers.iter().any(|p| {
            p.id == peer
                && p.capabilities
                    .as_ref()
                    .is_some_and(|c| c.contains_key(feature))
        })
    }
    /// After a send failed because its device went away, wait for the device
    /// to return. The transfer shows as waiting for it and can be cancelled.
    /// True when a new session is ready to take the file again.
    pub(crate) async fn await_resume(&self, peer: &str, id: &str, lost: &Arc<Session>) -> bool {
        let deadline = tokio::time::Instant::now() + RESUME_WINDOW;
        {
            let mut state = lock(&self.state);
            let Some(t) = state
                .snapshot
                .transfers
                .iter_mut()
                .find(|t| t.id == id && t.direction == "send")
            else {
                return false;
            };
            if matches!(t.status.as_str(), "cancelled" | "complete" | "failed") {
                return false;
            }
            t.status = "queued".into();
            t.error = None;
        }
        while tokio::time::Instant::now() < deadline && !self.stopped.load(Ordering::SeqCst) {
            if self.transfer_status(id) == "cancelled" {
                return false;
            }
            if self
                .authorized_session(peer)
                .is_ok_and(|s| !Arc::ptr_eq(&s, lost))
            {
                return true;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        false
    }
    /// Removes kept prefixes that expired or, with `peer`, came from it.
    pub(crate) fn remove_partials(&self, peer: Option<&str>) {
        let Ok(entries) = std::fs::read_dir(&self.config.receive_dir) else {
            return;
        };
        let from = peer.map(|p| format!("{PARTIAL_PREFIX}{}-", &p[..p.len().min(16)]));
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if !name.starts_with(PARTIAL_PREFIX) {
                continue;
            }
            let expired = entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_none_or(|age| age > PARTIAL_LIFETIME);
            if expired || from.as_deref().is_some_and(|f| name.starts_with(f)) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
}
