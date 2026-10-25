// SPDX-License-Identifier: GPL-3.0-only
use super::*;

const MAX_ITEMS: usize = 200;
const PAGE_SIZE: usize = 40;

// Preserve shared copies created by the earlier development layout while
// keeping identity storage compatible with its flat Windows ACL checks.
pub(crate) fn migrate_legacy(storage: &Path) -> Result<()> {
    let legacy = storage.join("shared");
    if !legacy.exists() {
        return Ok(());
    }
    ensure!(
        !std::fs::symlink_metadata(&legacy)?.file_type().is_symlink(),
        "Invalid legacy library"
    );
    let root = storage.with_extension("shared");
    security::secure_directory(&root)?;
    let mut files = vec![];
    for entry in std::fs::read_dir(&legacy)? {
        let entry = entry?;
        ensure!(files.len() < MAX_ITEMS, "Legacy library is too large");
        let id = entry.file_name().to_string_lossy().into_owned();
        ensure!(
            uuid::Uuid::parse_str(&id)?.to_string() == id,
            "Invalid legacy library item"
        );
        security::secure_directory(&entry.path())?;
        let entries = std::fs::read_dir(entry.path())?.collect::<std::io::Result<Vec<_>>>()?;
        ensure!(
            entries.len() == 1 && entries[0].file_type()?.is_file(),
            "Invalid legacy shared file"
        );
        let name = entries[0].file_name().to_string_lossy().into_owned();
        protocol::validate_file_name(&name)?;
        let destination = root.join(format!("{id}-{name}"));
        ensure!(!destination.exists(), "Legacy shared file already exists");
        files.push((entries[0].path(), destination, entry.path()));
    }
    for (source, destination, directory) in files {
        std::fs::rename(source, destination)?;
        std::fs::remove_dir(directory)?;
    }
    std::fs::remove_dir(legacy)?;
    Ok(())
}

impl Engine {
    fn library_root(&self) -> PathBuf {
        self.config.storage_dir.with_extension("shared")
    }

    // The identity store stays flat and separate from published content.
    // UUID-prefixed copies also keep the library flat for Windows ACL validation.
    fn shared_path(&self, id: &str) -> Result<PathBuf> {
        ensure!(
            uuid::Uuid::parse_str(id)?.to_string() == id,
            "Invalid shared file ID"
        );
        let root = self.library_root().canonicalize()?;
        ensure!(
            !std::fs::symlink_metadata(self.library_root())?
                .file_type()
                .is_symlink(),
            "Invalid library folder"
        );
        let prefix = format!("{id}-");
        for entry in std::fs::read_dir(&root)?.take(MAX_ITEMS + 32) {
            let entry = entry?;
            if entry.file_name().to_string_lossy().starts_with(&prefix) {
                let path = entry.path();
                ensure!(
                    std::fs::symlink_metadata(&path)?.file_type().is_file(),
                    "Invalid shared file"
                );
                ensure!(
                    path.canonicalize()?.starts_with(&root),
                    "Invalid shared file"
                );
                return Ok(path);
            }
        }
        bail!("Shared file is unavailable")
    }

    pub(crate) fn read_shared_items(&self) -> Result<Vec<SharedItem>> {
        let root = self.library_root();
        if !root.exists() {
            return Ok(vec![]);
        }
        security::secure_directory(&root)?;
        let mut items = vec![];
        for entry in std::fs::read_dir(root)?.take(MAX_ITEMS + 32) {
            let entry = entry?;
            let stored_name = entry.file_name().to_string_lossy().into_owned();
            let Some((id, name)) = stored_name.split_once('-').and_then(|_| {
                (stored_name.len() > 37 && stored_name.as_bytes()[36] == b'-')
                    .then(|| (&stored_name[..36], &stored_name[37..]))
            }) else {
                continue;
            };
            let Ok(path) = self.shared_path(id) else {
                continue;
            };
            let name = name.to_owned();
            protocol::validate_file_name(&name)?;
            let extension = path
                .extension()
                .and_then(|v| v.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            items.push(SharedItem {
                id: id.into(),
                name,
                size: path.metadata()?.len(),
                photo: matches!(
                    extension.as_str(),
                    "jpg" | "jpeg" | "png" | "webp" | "gif" | "heic" | "heif" | "avif"
                ),
            });
            if items.len() == MAX_ITEMS {
                break;
            }
        }
        items.sort_by(|a, b| {
            a.name
                .to_lowercase()
                .cmp(&b.name.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
        Ok(items)
    }

    pub fn add_shared_file(&self, path: &Path) -> Result<String> {
        ensure!(
            self.read_shared_items()?.len() < MAX_ITEMS,
            "Remove a shared file before adding more (limit 200)"
        );
        ensure!(
            std::fs::symlink_metadata(path)?.file_type().is_file(),
            "Choose a regular file"
        );
        let name = path
            .file_name()
            .and_then(|v| v.to_str())
            .context("Invalid file name")?;
        protocol::validate_file_name(name)?;
        ensure!(
            name.len() <= 218,
            "Shared file names can contain up to 218 bytes. Shorten this name and try again."
        );
        let size = path.metadata()?.len();
        ensure!(
            size <= protocol::MAX_FILE_SIZE,
            "File exceeds the 10 GB limit"
        );
        security::secure_directory(&self.library_root())?;
        let id = uuid::Uuid::new_v4().to_string();
        let temporary = self.library_root().join(format!(".import-{id}"));

        let result = (|| -> Result<()> {
            std::fs::copy(path, &temporary)?;
            std::fs::rename(&temporary, self.library_root().join(format!("{id}-{name}")))?;
            Ok(())
        })();
        if result.is_err() {
            let _ = std::fs::remove_file(&temporary);
        }
        result?;
        lock(&self.state).snapshot.shared_items = self.read_shared_items()?;
        Ok(id)
    }

    pub fn remove_shared_file(&self, id: &str) -> Result<()> {
        let path = self.shared_path(id)?;
        std::fs::remove_file(&path)?;
        lock(&self.state).snapshot.shared_items = self.read_shared_items()?;
        Ok(())
    }

    pub fn browse_library(&self, peer: &str, offset: u32) -> Result<()> {
        ensure!(offset < MAX_ITEMS as u32, "Invalid page");
        let session = self.authorized_session(peer)?;
        let id = uuid::Uuid::new_v4().to_string();
        let mut state = lock(&self.state);
        session.tx.try_send(Frame::Control(Control::LibraryList {
            id: id.clone(),
            offset,
        }))?;
        state.snapshot.libraries.retain(|v| v.peer_id != peer);
        state.snapshot.libraries.push(RemoteLibrary {
            peer_id: peer.into(),
            request_id: id,
            items: vec![],
            next_offset: None,
            loading: true,
            error: None,
        });
        Ok(())
    }

    pub fn download_shared_file(&self, peer: &str, item: &str) -> Result<()> {
        uuid::Uuid::parse_str(item)?;
        let session = self.authorized_session(peer)?;
        ensure!(
            lock(&self.state)
                .trusted
                .get(peer)
                .is_some_and(|p| p.permissions.receive_files),
            "Allow files from this device before downloading"
        );
        let id = uuid::Uuid::new_v4().to_string();
        session
            .tx
            .try_send(Frame::Control(Control::LibraryDownload {
                id,
                item_id: item.into(),
            }))?;
        Ok(())
    }

    pub(crate) fn library_page(
        &self,
        peer: &str,
        offset: u32,
    ) -> Result<(Vec<SharedItem>, Option<u32>)> {
        ensure!(
            lock(&self.state)
                .trusted
                .get(peer)
                .is_some_and(|p| p.permissions.share_library),
            "This device has not allowed library browsing"
        );
        let items = self.read_shared_items()?;
        let start = offset as usize;
        ensure!(start <= items.len(), "Refresh the library to continue");
        let end = (start + PAGE_SIZE).min(items.len());
        Ok((
            items[start..end].to_vec(),
            (end < items.len()).then_some(end as u32),
        ))
    }

    pub(crate) fn library_download_allowed(&self, peer: &str, path: &Path) -> Result<()> {
        ensure!(
            lock(&self.state)
                .trusted
                .get(peer)
                .is_some_and(|p| p.permissions.share_library),
            "Library sharing has been turned off"
        );
        ensure!(
            std::fs::symlink_metadata(path)?.file_type().is_file(),
            "Shared file was removed"
        );
        Ok(())
    }

    pub(crate) fn serve_shared_file(self: &Arc<Self>, peer: &str, item: &str) -> Result<()> {
        ensure!(
            lock(&self.state)
                .trusted
                .get(peer)
                .is_some_and(|p| p.permissions.share_library),
            "This device has not allowed library browsing"
        );
        let path = self.shared_path(item)?;
        let stored = path
            .file_name()
            .and_then(|n| n.to_str())
            .context("Shared file unavailable")?;
        self.send_file_kind(peer, &path, true, Some(&stored[37..]))?;
        Ok(())
    }
}
