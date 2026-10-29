// SPDX-License-Identifier: GPL-3.0-only
//! Device groups (plan §14, Phase 4, 4.3): this device's own named sets of
//! paired devices, such as "My devices" or "My computers", to send to in one
//! step. Groups are local, sealed in `groups.bin` and never sent to others.
//! Members are paired devices; forgetting a device removes it everywhere.
use super::*;
use serde::{Deserialize, Serialize};

const GROUPS_FILE: &str = "groups.bin";
const GROUP_LIMIT: usize = 32;
const MEMBER_LIMIT: usize = 64;
/// The group "It's mine" adds a device to.
pub const MY_DEVICES: &str = "My devices";

/// What a send to a group did for each member.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupSend {
    pub peer_id: String,
    /// The message or transfer id when it was sent or queued.
    pub id: Option<String>,
    pub error: Option<String>,
}

impl Engine {
    pub(crate) fn load_groups(&self) -> Vec<DeviceGroup> {
        std::fs::read(self.config.storage_dir.join(GROUPS_FILE))
            .ok()
            .and_then(|data| history::open(&self.identity.key, &data).ok())
            .and_then(|plain| serde_json::from_slice(&plain).ok())
            .unwrap_or_default()
    }
    fn save_groups(&self, groups: &[DeviceGroup]) -> Result<()> {
        let path = self.config.storage_dir.join(GROUPS_FILE);
        if groups.is_empty() {
            let _ = std::fs::remove_file(path);
            return Ok(());
        }
        let sealed = history::seal(&self.identity.key, &serde_json::to_vec(groups)?)?;
        security::atomic_write(&path, &sealed)
    }
    /// Applies a change to the groups, keeping only paired members, and saves.
    fn change_groups<T>(
        &self,
        change: impl FnOnce(&mut Vec<DeviceGroup>) -> Result<T>,
    ) -> Result<T> {
        let mut state = lock(&self.state);
        let mut groups = state.snapshot.groups.clone();
        let result = change(&mut groups)?;
        for group in &mut groups {
            group
                .members
                .retain(|m| state.trusted.get(m).is_some_and(|p| p.paired));
        }
        self.save_groups(&groups)?;
        state.snapshot.groups = groups;
        Ok(result)
    }
    fn checked_members(&self, members: &[String]) -> Result<Vec<String>> {
        ensure!(
            members.len() <= MEMBER_LIMIT,
            "A group holds up to 64 devices"
        );
        let state = lock(&self.state);
        let mut out: Vec<String> = vec![];
        for m in members {
            ensure!(
                state.trusted.get(m).is_some_and(|p| p.paired),
                "Only paired devices can join a group"
            );
            if !out.contains(m) {
                out.push(m.clone());
            }
        }
        Ok(out)
    }
    pub fn create_group(&self, name: &str, members: &[String]) -> Result<String> {
        let name = name.trim();
        ensure!(valid_name(name), "Group names have 1–64 characters");
        let members = self.checked_members(members)?;
        self.change_groups(|groups| {
            ensure!(groups.len() < GROUP_LIMIT, "You can have up to 32 groups");
            ensure!(
                !groups.iter().any(|g| g.name.eq_ignore_ascii_case(name)),
                "You already have a group with this name"
            );
            let id = uuid::Uuid::new_v4().to_string();
            groups.push(DeviceGroup {
                id: id.clone(),
                name: name.into(),
                members,
            });
            Ok(id)
        })
    }
    pub fn rename_group(&self, id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        ensure!(valid_name(name), "Group names have 1–64 characters");
        self.change_groups(|groups| {
            ensure!(
                !groups
                    .iter()
                    .any(|g| g.id != id && g.name.eq_ignore_ascii_case(name)),
                "You already have a group with this name"
            );
            let group = groups
                .iter_mut()
                .find(|g| g.id == id)
                .context("Group not found")?;
            group.name = name.into();
            Ok(())
        })
    }
    pub fn set_group_members(&self, id: &str, members: &[String]) -> Result<()> {
        let members = self.checked_members(members)?;
        self.change_groups(|groups| {
            groups
                .iter_mut()
                .find(|g| g.id == id)
                .context("Group not found")?
                .members = members;
            Ok(())
        })
    }
    pub fn delete_group(&self, id: &str) -> Result<()> {
        self.change_groups(|groups| {
            let before = groups.len();
            groups.retain(|g| g.id != id);
            ensure!(groups.len() < before, "Group not found");
            Ok(())
        })
    }
    /// Adds a device to "My devices", making the group if needed.
    pub fn add_to_my_devices(&self, peer: &str) -> Result<()> {
        self.checked_members(&[peer.to_string()])?;
        self.change_groups(|groups| {
            match groups.iter_mut().find(|g| g.name == MY_DEVICES) {
                Some(group) if !group.members.iter().any(|m| m == peer) => {
                    ensure!(
                        group.members.len() < MEMBER_LIMIT,
                        "A group holds up to 64 devices"
                    );
                    group.members.push(peer.into());
                }
                Some(_) => {}
                None => {
                    ensure!(groups.len() < GROUP_LIMIT, "You can have up to 32 groups");
                    groups.push(DeviceGroup {
                        id: uuid::Uuid::new_v4().to_string(),
                        name: MY_DEVICES.into(),
                        members: vec![peer.into()],
                    });
                }
            }
            Ok(())
        })
    }
    /// Forgetting a device takes it out of every group.
    pub(crate) fn leave_groups(&self, peer: &str) {
        let _ = self.change_groups(|groups| {
            for group in groups.iter_mut() {
                group.members.retain(|m| m != peer);
            }
            Ok(())
        });
    }
    fn members(&self, group: &str) -> Result<Vec<String>> {
        let state = lock(&self.state);
        let group = state
            .snapshot
            .groups
            .iter()
            .find(|g| g.id == group)
            .context("Group not found")?;
        ensure!(!group.members.is_empty(), "This group has no devices yet");
        Ok(group.members.clone())
    }
    /// Text, a link or the clipboard to every member; offline members get it
    /// when they connect, as with one device.
    pub fn send_text_to_group(
        &self,
        group: &str,
        text: &str,
        kind: &str,
    ) -> Result<Vec<GroupSend>> {
        ensure!(
            kind != "clipboardSync",
            "Synced clipboard goes to one device at a time"
        );
        Ok(self
            .members(group)?
            .into_iter()
            .map(|peer| {
                let result = self.send_text(&peer, text, kind);
                GroupSend {
                    peer_id: peer,
                    id: result.as_ref().ok().cloned(),
                    error: result.err().map(|e| e.to_string()),
                }
            })
            .collect())
    }
    /// A file or folder to every member: connected members get it now, the
    /// others when they connect while this device keeps running.
    pub fn send_to_group(self: &Arc<Self>, group: &str, path: &Path) -> Result<Vec<GroupSend>> {
        let folder = std::fs::metadata(path)
            .context("Read selected file")?
            .is_dir();
        Ok(self
            .members(group)?
            .into_iter()
            .map(|peer| {
                let result = match (folder, self.authorized_session(&peer).is_ok()) {
                    (true, true) => self.send_folder(&peer, path),
                    (true, false) => Err(anyhow::anyhow!("Device is offline")),
                    (false, true) => self.send_file(&peer, path),
                    (false, false) => self.queue_file(&peer, path),
                };
                GroupSend {
                    peer_id: peer,
                    id: result.as_ref().ok().cloned(),
                    error: result.err().map(|e| e.to_string()),
                }
            })
            .collect())
    }
    /// A file for a paired device that is away: its row waits for the device.
    fn queue_file(self: &Arc<Self>, peer: &str, path: &Path) -> Result<String> {
        ensure!(
            lock(&self.state)
                .trusted
                .get(peer)
                .is_some_and(|p| p.paired),
            "Device is offline"
        );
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
        let id = uuid::Uuid::new_v4().to_string();
        self.add_transfer(Transfer {
            id: id.clone(),
            peer_id: peer.into(),
            file_name: name.clone(),
            total_bytes: metadata.len(),
            transferred_bytes: 0,
            direction: "send".into(),
            status: "queued".into(),
            error: None,
            started_at: now(),
            folder: None,
        })?;
        let send = sends::PendingSend {
            id: id.clone(),
            peer: peer.into(),
            path: path.to_path_buf(),
            name,
            size: metadata.len(),
            folder: false,
            queued_at: now(),
        };
        self.remember_send(send.clone());
        self.spawn_file_send(send, None, false);
        Ok(id)
    }
}
