// SPDX-License-Identifier: GPL-3.0-only
//! Sending folders (plan §14, Phase 4, 4.2 part 2). One `FolderOffer` is
//! accepted, asked about or refused like a file; its files then arrive as
//! `FolderFile`s placed under one new folder in the receive folder, with
//! their structure and never outside it. Only devices listing `files.folders`
//! are offered folders. The folder is a transfer row whose `folder` is its own
//! id; each file is a row whose `folder` is the folder's id.
use super::*;

pub(crate) const MAX_FILES: usize = 10_000;
const MAX_DEPTH: usize = 16;
/// The whole folder, not each file, is limited by this.
pub(crate) const MAX_FOLDER_SIZE: u64 = 64 * 1024 * 1024 * 1024;
const FOLDER_LIFETIME: Duration = Duration::from_secs(86_400);

pub(crate) struct FolderIn {
    pub peer: String,
    /// The folder made for this offer, inside the receive folder.
    pub dir: PathBuf,
    pub files: u32,
    pub size: u64,
    /// Paths offered so far with their sizes; a resumed file comes again.
    pub offered: HashMap<String, u64>,
    pub completed: u32,
    pub at: Instant,
}

/// Where an offered file goes.
pub(crate) enum Placement {
    Plain,
    Folder {
        folder: String,
        /// Its parent folder, inside the folder made for the offer.
        dir: PathBuf,
        /// Its path as shown, starting with the folder's name.
        shown: String,
    },
    /// Its folder ended, was refused or is unknown.
    Refused,
}

/// A relative path's segments, each checked like a file name.
pub(crate) fn segments(path: &str) -> Result<Vec<&str>> {
    ensure!(path.len() <= 4096, "Invalid path in folder");
    let parts: Vec<&str> = path.split('/').collect();
    ensure!(parts.len() <= MAX_DEPTH, "Invalid path in folder");
    for part in &parts {
        protocol::validate_file_name(part)?;
    }
    Ok(parts)
}

pub(crate) struct Entry {
    pub path: String,
    pub source: PathBuf,
    pub size: u64,
}

/// The regular files under `root` in a stable order. Links and special
/// files are skipped; a name another device couldn't save stops the send.
pub(crate) fn walk(root: &Path) -> Result<(Vec<Entry>, u64)> {
    let mut files = vec![];
    let mut total = 0u64;
    let mut pending = vec![(root.to_path_buf(), String::new())];
    while let Some((dir, prefix)) = pending.pop() {
        let mut entries = std::fs::read_dir(&dir)
            .context("Read selected folder")?
            .collect::<std::io::Result<Vec<_>>>()?;
        entries.sort_by_key(|e| std::cmp::Reverse(e.file_name()));
        for entry in entries {
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| anyhow::anyhow!("A name in this folder isn’t valid Unicode"))?;
            protocol::validate_file_name(&name)
                .with_context(|| format!("“{name}” can’t be sent"))?;
            let path = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            let metadata = std::fs::symlink_metadata(entry.path())?;
            if metadata.is_dir() {
                ensure!(
                    path.split('/').count() < MAX_DEPTH,
                    "This folder is nested too deeply"
                );
                pending.push((entry.path(), path));
            } else if metadata.is_file() {
                ensure!(
                    metadata.len() <= protocol::MAX_FILE_SIZE,
                    "“{path}” exceeds the 10 GiB transfer limit"
                );
                total += metadata.len();
                files.push(Entry {
                    path,
                    source: entry.path(),
                    size: metadata.len(),
                });
                ensure!(
                    files.len() <= MAX_FILES,
                    "This folder has over 10,000 files"
                );
            }
        }
    }
    ensure!(!files.is_empty(), "This folder has no files to send");
    ensure!(
        total <= MAX_FOLDER_SIZE,
        "This folder exceeds the 64 GiB limit"
    );
    files.sort_by(|a, b| a.path.cmp(&b.path));
    Ok((files, total))
}

impl Engine {
    /// Sends a folder and everything in it to a device that lists `files.folders`.
    pub fn send_folder(self: &Arc<Self>, peer: &str, dir: &Path) -> Result<String> {
        let session = self.authorized_session(peer)?;
        ensure!(
            self.peer_lists(peer, "files.folders"),
            "This device can’t receive folders yet"
        );
        ensure!(
            std::fs::metadata(dir)
                .context("Read selected folder")?
                .is_dir(),
            "Select a folder"
        );
        let name = dir
            .file_name()
            .and_then(|n| n.to_str())
            .context("Folder name must be valid Unicode")?
            .to_string();
        protocol::validate_file_name(&name)?;
        let (entries, size) = walk(dir)?;
        let id = uuid::Uuid::new_v4().to_string();
        self.add_transfer(Transfer {
            id: id.clone(),
            peer_id: peer.into(),
            file_name: name.clone(),
            total_bytes: size,
            transferred_bytes: 0,
            direction: "send".into(),
            status: "queued".into(),
            error: None,
            started_at: now(),
            folder: Some(id.clone()),
        })?;
        let e = self.clone();
        let peer = peer.to_string();
        let folder = id.clone();
        let task = self.runtime.spawn(async move {
            let mut session = session;
            loop {
                let sender = session.tx.clone();
                let resumable = e.peer_lists(&peer, "files.resume");
                let Err(mut err) = e
                    .send_folder_async(&peer, &session, &folder, &name, &entries, size)
                    .await
                else {
                    break;
                };
                let gone = session.tx.is_closed()
                    || !e
                        .authorized_session(&peer)
                        .is_ok_and(|s| Arc::ptr_eq(&s, &session));
                if resumable && gone {
                    if e.await_resume(&peer, &folder, &session).await {
                        if let Ok(next) = e.authorized_session(&peer) {
                            session = next;
                            continue;
                        }
                    }
                    err = anyhow::anyhow!("Device disconnected");
                }
                if e.transfer_status(&folder) != "failed" {
                    e.update_transfer(&folder, "failed", None, Some(err.to_string()));
                }
                let _ = sender
                    .send(Frame::Control(Control::Cancel { id: folder.clone() }))
                    .await;
                break;
            }
        });
        self.track_task(task.abort_handle());
        Ok(id)
    }
    async fn send_folder_async(
        &self,
        peer: &str,
        session: &Arc<Session>,
        folder: &str,
        name: &str,
        entries: &[Entry],
        size: u64,
    ) -> Result<()> {
        self.update_transfer(folder, "queued", None, None);
        session
            .tx
            .send(Frame::Control(Control::FolderOffer {
                id: folder.into(),
                name: name.into(),
                files: entries.len() as u32,
                size,
            }))
            .await?;
        let offered = tokio::time::Instant::now();
        loop {
            ensure!(!session.tx.is_closed(), "Device disconnected");
            let limit = match self.transfer_status(folder).as_str() {
                "queued" => Duration::from_secs(20),
                "waiting" => offers::OFFER_WAIT,
                _ => break,
            };
            ensure!(
                offered.elapsed() < limit,
                "Receiving device did not accept this folder"
            );
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        ensure!(
            self.transfer_status(folder) == "sending",
            "Transfer stopped"
        );
        // A device that kept this folder says how many files it already has.
        let start = lock(&self.state).resume_from.remove(folder).unwrap_or(0);
        let start = usize::try_from(start)?.min(entries.len());
        let mut done: u64 = entries[..start].iter().map(|e| e.size).sum();
        self.update_transfer(folder, "sending", Some(done), None);
        for entry in &entries[start..] {
            ensure!(
                self.transfer_status(folder) == "sending",
                "Transfer stopped"
            );
            let child = self.folder_child(peer, folder, name, entry)?;
            let result = self
                .send_file_async(
                    peer,
                    session.clone(),
                    child,
                    &entry.source,
                    (
                        entry.path.rsplit('/').next().unwrap_or(&entry.path),
                        entry.size,
                    ),
                    Origin::Folder {
                        folder,
                        path: &entry.path,
                    },
                )
                .await;
            if let Err(err) = result {
                let id = child.to_string();
                if !["failed", "queued"].contains(&self.transfer_status(&id).as_str()) {
                    self.update_transfer(&id, "failed", None, Some(err.to_string()));
                }
                let _ = session.tx.try_send(Frame::Control(Control::Cancel { id }));
                return Err(err);
            }
            done += entry.size;
            self.update_transfer(folder, "sending", Some(done), None);
        }
        session
            .tx
            .send(Frame::Control(Control::FileEnd { id: folder.into() }))
            .await?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
        while self.transfer_status(folder) == "sending" {
            ensure!(
                tokio::time::Instant::now() < deadline,
                "Receiving device did not confirm this folder"
            );
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        Ok(())
    }
    /// The row for one file of a folder; a file sent again after a disconnect
    /// keeps its row.
    fn folder_child(
        &self,
        peer: &str,
        folder: &str,
        name: &str,
        entry: &Entry,
    ) -> Result<uuid::Uuid> {
        let shown = format!("{name}/{}", entry.path);
        let mut state = lock(&self.state);
        if let Some(t) =
            state.snapshot.transfers.iter_mut().find(|t| {
                t.folder.as_deref() == Some(folder) && t.id != folder && t.file_name == shown
            })
        {
            t.status = "hashing".into();
            t.error = None;
            return Ok(uuid::Uuid::parse_str(&t.id)?);
        }
        let id = uuid::Uuid::new_v4();
        Self::add_transfer_locked(
            &mut state,
            Transfer {
                id: id.to_string(),
                peer_id: peer.into(),
                file_name: shown,
                total_bytes: entry.size,
                transferred_bytes: 0,
                direction: "send".into(),
                status: "hashing".into(),
                error: None,
                started_at: now(),
                folder: Some(folder.into()),
            },
        )?;
        Ok(id)
    }

    /// Accepts a folder: makes its folder in the receive folder and its row.
    /// A folder this device already holds part of answers with its count.
    pub(crate) fn accept_folder(
        &self,
        state: &mut State,
        peer: &str,
        id: &str,
        name: &str,
        files: u32,
        size: u64,
    ) -> Result<Control> {
        if let Some(known) = state.folders_in.get(id).filter(|f| f.peer == peer) {
            let completed = known.completed;
            if let Some(t) = state
                .snapshot
                .transfers
                .iter_mut()
                .find(|t| t.id == id && t.direction == "receive")
            {
                t.status = "receiving".into();
                t.error = None;
            }
            return Ok(
                if completed > 0 && self.peer_lists_locked(state, peer, "files.resume") {
                    Control::FileResume {
                        id: id.into(),
                        offset: completed.into(),
                    }
                } else {
                    Control::FileAccept { id: id.into() }
                },
            );
        }
        ensure!(state.folders_in.len() < 8, "Too many incoming folders");
        std::fs::create_dir_all(&self.config.receive_dir)?;
        let mut made = None;
        for i in 0..1000 {
            let shown = if i == 0 {
                name.to_string()
            } else {
                format!("{name} ({i})")
            };
            match std::fs::create_dir(self.config.receive_dir.join(&shown)) {
                Ok(()) => {
                    made = Some(shown);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).context("Make the received folder"),
            }
        }
        let shown = made.context("Too many folders with this name")?;
        state
            .snapshot
            .transfers
            .retain(|t| !(t.id == id && t.direction == "receive"));
        Self::add_transfer_locked(
            state,
            Transfer {
                id: id.into(),
                peer_id: peer.into(),
                file_name: shown.clone(),
                total_bytes: size,
                transferred_bytes: 0,
                direction: "receive".into(),
                status: "receiving".into(),
                error: None,
                started_at: now(),
                folder: Some(id.into()),
            },
        )?;
        state.folders_in.insert(
            id.into(),
            FolderIn {
                peer: peer.into(),
                dir: self.config.receive_dir.join(shown),
                files,
                size,
                offered: HashMap::new(),
                completed: 0,
                at: Instant::now(),
            },
        );
        Ok(Control::FileAccept { id: id.into() })
    }
    fn peer_lists_locked(&self, state: &State, peer: &str, feature: &str) -> bool {
        state.snapshot.peers.iter().any(|p| {
            p.id == peer
                && p.capabilities
                    .as_ref()
                    .is_some_and(|c| c.contains_key(feature))
        })
    }
    /// Turns a folder's file into the file offer it stands for, and says where
    /// it goes. Anything else passes through.
    pub(crate) fn place(&self, peer: &str, frame: Frame) -> Result<(Frame, Placement)> {
        let Frame::Control(Control::FolderFile {
            id,
            folder,
            path,
            size,
            sha256,
        }) = frame
        else {
            return Ok((frame, Placement::Plain));
        };
        let parts = segments(&path)?;
        let name = parts[parts.len() - 1].to_string();
        let offer = Frame::Control(Control::FileOffer {
            id,
            name,
            size,
            sha256,
        });
        let mut state = lock(&self.state);
        let Some(target) = state.folders_in.get_mut(&folder).filter(|f| f.peer == peer) else {
            return Ok((offer, Placement::Refused));
        };
        let again = target.offered.get(&path) == Some(&size);
        let offered: u64 = target.offered.values().sum();
        if !again
            && (target.offered.len() >= target.files as usize
                || offered.saturating_add(size) > target.size)
        {
            return Ok((offer, Placement::Refused));
        }
        target.offered.insert(path.clone(), size);
        let dir = parts[..parts.len() - 1]
            .iter()
            .fold(target.dir.clone(), |dir, part| dir.join(part));
        let shown = format!(
            "{}/{path}",
            target
                .dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
        );
        Ok((offer, Placement::Folder { folder, dir, shown }))
    }
    /// A published file counts towards its folder's progress.
    pub(crate) fn folder_file_done(state: &mut State, folder: &str, bytes: u64) {
        if let Some(f) = state.folders_in.get_mut(folder) {
            f.completed += 1;
        }
        if let Some(t) = state
            .snapshot
            .transfers
            .iter_mut()
            .find(|t| t.id == folder && t.direction == "receive")
        {
            t.transferred_bytes = t.transferred_bytes.saturating_add(bytes).min(t.total_bytes);
        }
    }
    /// The sender says the folder is done: it is complete when every file arrived.
    pub(crate) fn finish_folder(&self, peer: &str, id: &str) -> Option<Control> {
        let mut state = lock(&self.state);
        let folder = state.folders_in.get(id).filter(|f| f.peer == peer)?;
        let ok = folder.completed == folder.files;
        state.folders_in.remove(id);
        let error = (!ok).then(|| "Some files in this folder didn’t arrive".to_string());
        if let Some(t) = state
            .snapshot
            .transfers
            .iter_mut()
            .find(|t| t.id == id && t.direction == "receive")
        {
            t.status = if ok { "complete" } else { "failed" }.into();
            t.error.clone_from(&error);
        }
        Some(Control::FileResult {
            id: id.into(),
            ok,
            error: error.map(|_| "Receiving device could not verify or save the file".into()),
        })
    }
    /// Folders whose sender never came back are forgotten after a day.
    pub(crate) fn expire_folders(state: &mut State) {
        state
            .folders_in
            .retain(|_, f| f.at.elapsed() < FOLDER_LIFETIME);
    }
}
