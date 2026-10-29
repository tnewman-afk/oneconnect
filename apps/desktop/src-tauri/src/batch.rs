// SPDX-License-Identifier: GPL-3.0-only
//! Picker paths never leave this process. Dispatch and cancellation share one
//! ownership gate, so a late send result cannot become an unowned transfer.
use serde::Serialize;
use serde_json::Value;
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use uuid::Uuid;

pub const MAX_FILES: usize = 32;
const QUEUE_LIFETIME: Duration = Duration::from_secs(7 * 24 * 60 * 60);
pub enum SendError {
    Rejected(String),
    Uncertain(String),
}

pub trait Backend: Send + Sync {
    fn snapshot(&self) -> Result<Value, String>;
    fn send(&self, peer: &str, path: &std::path::Path) -> Result<String, SendError>;
    fn cancel(&self, transfer: &str) -> Result<(), String>;
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSummary {
    pub index: usize,
    pub file_name: String,
    pub total_bytes: u64,
    pub transferred_bytes: u64,
    pub status: String,
    pub transfer_id: Option<String>,
    pub error: Option<String>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchSummary {
    pub id: String,
    pub peer_id: String,
    pub peer_name: String,
    pub status: String,
    pub items: Vec<FileSummary>,
    pub error: Option<String>,
}
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    pub revision: u64,
    pub picking: bool,
    pub batch: Option<BatchSummary>,
}

struct Batch {
    summary: BatchSummary,
    paths: Vec<Option<PathBuf>>,
    active: Option<usize>,
    running: bool,
    expires_at: Instant,
}
#[derive(Default)]
struct State {
    revision: u64,
    picker: Option<String>,
    batch: Option<Batch>,
}
pub struct Queue {
    state: Mutex<State>,
    backend: Arc<dyn Backend>,
}
pub struct Picker {
    queue: Arc<Queue>,
    ticket: String,
    peer: String,
    name: String,
}
impl Drop for Picker {
    fn drop(&mut self) {
        let mut state = self.queue.state.lock().unwrap_or_else(|e| e.into_inner());
        if state.picker.as_deref() == Some(&self.ticket) {
            state.picker = None;
            state.revision += 1;
        }
    }
}
fn envelope(state: &State) -> Envelope {
    Envelope {
        revision: state.revision,
        picking: state.picker.is_some(),
        batch: state.batch.as_ref().map(|b| b.summary.clone()),
    }
}
fn terminal(status: &str) -> bool {
    matches!(status, "complete" | "failed" | "cancelled")
}
fn paired(snapshot: &Value, peer: &str) -> bool {
    snapshot
        .pointer("/snapshot/peers")
        .and_then(Value::as_array)
        .is_some_and(|peers| peers.iter().any(|p| p["id"] == peer && p["paired"] == true))
}
fn ready(snapshot: &Value, peer: &str) -> bool {
    snapshot
        .pointer("/snapshot/peers")
        .and_then(Value::as_array)
        .is_some_and(|peers| {
            peers
                .iter()
                .any(|p| p["id"] == peer && p["paired"] == true && p["online"] == true)
        })
}
fn transfers(snapshot: &Value) -> &[Value] {
    snapshot
        .pointer("/snapshot/transfers")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}
fn active(status: &str) -> bool {
    matches!(
        status,
        "hashing" | "queued" | "waiting" | "sending" | "receiving"
    )
}
fn stop_pending(batch: &mut Batch) {
    for (index, path) in batch.paths.iter_mut().enumerate() {
        if path.take().is_some() {
            batch.summary.items[index].status = "cancelled".into();
        }
    }
}
fn update_file(item: &mut FileSummary, transfer: &Value) {
    item.total_bytes = transfer["totalBytes"].as_u64().unwrap_or(item.total_bytes);
    item.transferred_bytes = transfer["transferredBytes"]
        .as_u64()
        .unwrap_or(item.transferred_bytes);
    item.status = transfer["status"]
        .as_str()
        .unwrap_or("interrupted")
        .to_owned();
    item.error = transfer["error"].as_str().map(str::to_owned);
}
fn readable_file(path: &std::path::Path) -> Result<u64, String> {
    let before =
        std::fs::metadata(path).map_err(|_| "This file’s details are unavailable.".to_owned())?;
    // A folder is sent whole; its size is known once the service reads it.
    if before.is_dir() {
        return Ok(0);
    }
    if !before.is_file() {
        return Err("Choose a regular file to send.".into());
    }
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // A source replaced by a FIFO between metadata and open must not
        // block the ownership gate or make Cancel wait for a writer.
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOCTTY);
    }
    let file = options
        .open(path)
        .map_err(|_| "This file can’t be read. Choose it again when it’s available.".to_owned())?;
    let metadata = file
        .metadata()
        .map_err(|_| "This file’s details are unavailable.".to_owned())?;
    if !metadata.is_file() {
        return Err("Choose a regular file to send.".into());
    }
    if metadata.len() > 10 * 1024 * 1024 * 1024 {
        return Err("This file exceeds the 10 GiB transfer limit.".into());
    }
    Ok(metadata.len())
}
fn finish(batch: &mut Batch) {
    batch.running = false;
    batch.summary.status = if batch
        .summary
        .items
        .iter()
        .any(|i| i.status == "failed" || i.status == "cancelled")
    {
        "partial"
    } else {
        "complete"
    }
    .into();
}
impl Queue {
    pub fn new(backend: Arc<dyn Backend>) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State::default()),
            backend,
        })
    }
    pub fn snapshot(&self) -> Envelope {
        envelope(&self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub fn reserve(self: &Arc<Self>, peer: String, name: String) -> Result<Picker, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Please restart OneConnect.")?;
        if state.picker.is_some() {
            return Err("Finish choosing files before opening another selection.".into());
        }
        if state.batch.as_ref().is_some_and(|b| b.running) {
            return Err("Finish or cancel your current batch before choosing more files.".into());
        }
        let ticket = Uuid::new_v4().to_string();
        state.picker = Some(ticket.clone());
        state.revision += 1;
        Ok(Picker {
            queue: self.clone(),
            ticket,
            peer,
            name,
        })
    }
    pub fn start(&self, picker: &Picker, paths: Vec<PathBuf>) -> Result<Envelope, String> {
        if paths.is_empty() || paths.len() > MAX_FILES {
            return Err("Choose between 1 and 32 files.".into());
        }
        let mut items = Vec::with_capacity(paths.len());
        let mut remaining = Vec::with_capacity(paths.len());
        for (index, path) in paths.iter().enumerate() {
            if !path.is_absolute() {
                return Err("Choose files stored on this computer.".into());
            }
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("A selected file has an unsupported name.")?;
            let metadata = readable_file(path);
            let (bytes, error) = match metadata {
                Ok(bytes) => {
                    remaining.push(Some(path.clone()));
                    (bytes, None)
                }
                Err(error) => {
                    remaining.push(None);
                    (0, Some(error))
                }
            };
            items.push(FileSummary {
                index,
                file_name: name.to_owned(),
                total_bytes: bytes,
                transferred_bytes: 0,
                status: if error.is_some() { "failed" } else { "waiting" }.into(),
                transfer_id: None,
                error,
            });
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Please restart OneConnect.")?;
        if state.picker.as_deref() != Some(&picker.ticket) {
            return Err("That file selection is no longer available.".into());
        }
        let running = remaining.iter().any(Option::is_some);
        state.batch = Some(Batch {
            summary: BatchSummary {
                id: Uuid::new_v4().to_string(),
                peer_id: picker.peer.clone(),
                peer_name: picker.name.clone(),
                status: if running { "running" } else { "partial" }.into(),
                items,
                error: None,
            },
            paths: remaining,
            active: None,
            running,
            expires_at: Instant::now() + QUEUE_LIFETIME,
        });
        state.picker = None;
        state.revision += 1;
        Ok(envelope(&state))
    }
    pub fn cancel(&self, id: &str) -> Result<Envelope, String> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| "Please restart OneConnect.")?;
        let batch = state
            .batch
            .as_mut()
            .filter(|b| b.summary.id == id)
            .ok_or("That batch is no longer available.")?;
        if !batch.running {
            return Ok(envelope(&state));
        }
        stop_pending(batch);
        if let Some(index) = batch.active.take() {
            let transfer = batch.summary.items[index]
                .transfer_id
                .clone()
                .ok_or("Couldn’t identify this transfer.")?;
            let _ = self.backend.cancel(&transfer);
            // Cancellation acknowledgement alone does not decide the receipt:
            // the receiving device may have completed just before cancellation.
            if let Ok(snapshot) = self.backend.snapshot() {
                if let Some(transfer) = transfers(&snapshot).iter().find(|t| {
                    t["id"] == transfer
                        && t["peerId"] == batch.summary.peer_id
                        && t["direction"] == "send"
                        && terminal(t["status"].as_str().unwrap_or(""))
                }) {
                    update_file(&mut batch.summary.items[index], transfer);
                } else {
                    batch.summary.items[index].status = "interrupted".into();
                    batch.summary.items[index].error = Some(
                        "Couldn’t confirm this file’s result. Check Transfers before retrying."
                            .into(),
                    );
                }
            } else {
                batch.summary.items[index].status = "interrupted".into();
                batch.summary.items[index].error = Some(
                    "Couldn’t confirm this file’s result. Check Transfers before retrying.".into(),
                );
            }
        }
        batch.running = false;
        batch.summary.status = if batch.summary.items.iter().all(|i| i.status == "complete") {
            "complete"
        } else {
            "cancelled"
        }
        .into();
        state.revision += 1;
        Ok(envelope(&state))
    }
    /// One worker per process; polling waits happen outside the ownership gate.
    pub fn step(&self, id: &str) -> bool {
        {
            let state = self.state.lock().unwrap_or_else(|e| e.into_inner());
            if !state
                .batch
                .as_ref()
                .is_some_and(|b| b.running && b.summary.id == id)
            {
                return false;
            }
        }
        let snapshot = self.backend.snapshot();
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        let Some(batch) = state
            .batch
            .as_mut()
            .filter(|b| b.running && b.summary.id == id)
        else {
            return false;
        };
        let snapshot = match snapshot {
            Ok(snapshot) => snapshot,
            Err(_) => {
                stop_pending(batch);
                if let Some(index) = batch.active.take() {
                    batch.summary.items[index].status = "interrupted".into();
                    batch.summary.items[index].error = Some(
                        "Couldn’t confirm this file’s result. Check Transfers before retrying."
                            .into(),
                    );
                }
                batch.summary.status = "interrupted".into();
                batch.summary.error = Some(
                    "The connection service is unavailable. Remaining files have stopped.".into(),
                );
                batch.running = false;
                state.revision += 1;
                return false;
            }
        };
        if let Some(index) = batch.active {
            let job = batch.summary.items[index]
                .transfer_id
                .clone()
                .unwrap_or_default();
            let Some(transfer) = transfers(&snapshot).iter().find(|t| {
                t["id"] == job && t["peerId"] == batch.summary.peer_id && t["direction"] == "send"
            }) else {
                batch.summary.items[index].status = "interrupted".into();
                batch.summary.items[index].error = Some("This transfer is no longer available. Check the receiving device before retrying.".into());
                stop_pending(batch);
                batch.active = None;
                batch.running = false;
                batch.summary.status = "interrupted".into();
                state.revision += 1;
                return false;
            };
            update_file(&mut batch.summary.items[index], transfer);
            if terminal(&batch.summary.items[index].status) {
                batch.active = None;
                if batch.summary.items[index].status == "failed" {
                    stop_pending(batch);
                    batch.running = false;
                    batch.summary.status = "stopped".into();
                    batch.summary.error =
                        Some("A file couldn’t finish. Remaining files have stopped.".into());
                    state.revision += 1;
                    return false;
                }
            } else {
                if !ready(&snapshot, &batch.summary.peer_id) {
                    let _ = self.backend.cancel(&job);
                    let receipt = self.backend.snapshot().ok().and_then(|snapshot| {
                        transfers(&snapshot)
                            .iter()
                            .find(|t| {
                                t["id"] == job
                                    && t["peerId"] == batch.summary.peer_id
                                    && t["direction"] == "send"
                                    && terminal(t["status"].as_str().unwrap_or(""))
                            })
                            .cloned()
                    });
                    if let Some(receipt) = receipt {
                        update_file(&mut batch.summary.items[index], &receipt);
                    } else {
                        batch.summary.items[index].status = "interrupted".into();
                        batch.summary.items[index].error = Some("Couldn’t confirm this file’s result. Check the receiving device before retrying.".into());
                    }
                    stop_pending(batch);
                    batch.active = None;
                    batch.running = false;
                    batch.summary.status = "interrupted".into();
                    batch.summary.error =
                        Some("The connection changed. Choose remaining files again.".into());
                    state.revision += 1;
                    return false;
                }
                state.revision += 1;
                return true;
            }
        }
        if !batch.paths.iter().any(Option::is_some) {
            finish(batch);
            state.revision += 1;
            return false;
        }
        if !paired(&snapshot, &batch.summary.peer_id) {
            stop_pending(batch);
            batch.running = false;
            batch.summary.status = "interrupted".into();
            batch.summary.error = Some(
                "This device is no longer paired. Pair it again to send the remaining files."
                    .into(),
            );
            state.revision += 1;
            return false;
        }
        if Instant::now() >= batch.expires_at {
            let error = "These files expired after seven days. Choose them again to send.";
            for (index, path) in batch.paths.iter_mut().enumerate() {
                if path.take().is_some() {
                    batch.summary.items[index].status = "failed".into();
                    batch.summary.items[index].error = Some(error.into());
                }
            }
            batch.running = false;
            batch.summary.status = "stopped".into();
            batch.summary.error = Some(error.into());
            state.revision += 1;
            return false;
        }
        if !ready(&snapshot, &batch.summary.peer_id) {
            if batch.summary.status != "waiting_device" {
                batch.summary.status = "waiting_device".into();
                state.revision += 1;
            }
            return true;
        }
        let jobs = transfers(&snapshot);
        let global = jobs
            .iter()
            .filter(|t| active(t["status"].as_str().unwrap_or("")))
            .count();
        let outgoing = jobs
            .iter()
            .filter(|t| t["direction"] == "send" && active(t["status"].as_str().unwrap_or("")))
            .count();
        if global >= 16 || outgoing >= 4 {
            if batch.summary.status != "waiting" {
                batch.summary.status = "waiting".into();
                state.revision += 1;
            }
            return true;
        }
        let index = batch.paths.iter().position(Option::is_some).unwrap();
        let path = batch.paths[index].as_deref().unwrap();
        match readable_file(path) {
            Ok(bytes) => batch.summary.items[index].total_bytes = bytes,
            Err(error) => {
                batch.paths[index] = None;
                batch.summary.items[index].status = "failed".into();
                batch.summary.items[index].error = Some(error);
                state.revision += 1;
                return true;
            }
        }
        // Holding the gate across the short dispatch handoff means Cancel either
        // drains the path first or receives the newly owned job identifier.
        match self.backend.send(&batch.summary.peer_id, path) {
            Ok(job) => {
                batch.paths[index] = None;
                batch.summary.items[index].transfer_id = Some(job);
                batch.summary.items[index].status = "hashing".into();
                batch.active = Some(index);
                batch.summary.status = "running".into();
            }
            Err(SendError::Rejected(error)) if error.contains("Too many active transfers") => {
                batch.summary.status = "waiting".into();
            }
            Err(SendError::Rejected(error)) => {
                batch.paths[index] = None;
                batch.summary.items[index].status = "failed".into();
                batch.summary.items[index].error = Some(error);
                stop_pending(batch);
                batch.running = false;
                batch.summary.status = "stopped".into();
                batch.summary.error =
                    Some("A file couldn’t start. Remaining files have stopped.".into());
                state.revision += 1;
                return false;
            }
            Err(SendError::Uncertain(error)) => {
                batch.paths[index] = None;
                batch.summary.items[index].status = "interrupted".into();
                batch.summary.items[index].error = Some(error);
                stop_pending(batch);
                batch.running = false;
                batch.summary.status = "interrupted".into();
                batch.summary.error = Some(
                    "The transfer result is uncertain. Check the receiving device before retrying."
                        .into(),
                );
                state.revision += 1;
                return false;
            }
        }
        state.revision += 1;
        true
    }
    pub fn run(self: Arc<Self>, id: String) {
        while self.step(&id) {
            std::thread::sleep(Duration::from_millis(500));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Condvar,
    };

    type DispatchGate = Arc<(Mutex<(bool, bool)>, Condvar)>;
    struct FakeBackend {
        state: Mutex<Value>,
        sent: Mutex<Vec<(String, PathBuf)>>,
        cancelled: Mutex<Vec<String>>,
        send_error: Mutex<Option<SendError>>,
        snapshot_error: AtomicBool,
        complete_on_cancel: AtomicBool,
        gate: Option<DispatchGate>,
    }
    impl FakeBackend {
        fn new() -> Arc<Self> {
            Self::with_gate(None)
        }
        fn with_gate(gate: Option<DispatchGate>) -> Arc<Self> {
            Arc::new(Self {
                state: Mutex::new(
                    json!({"ok":true,"snapshot":{"peers":[{"id":"verified-phone","name":"Phone","paired":true,"online":true}],"transfers":[]}}),
                ),
                sent: Mutex::new(Vec::new()),
                cancelled: Mutex::new(Vec::new()),
                send_error: Mutex::new(None),
                snapshot_error: AtomicBool::new(false),
                complete_on_cancel: AtomicBool::new(false),
                gate,
            })
        }
        fn complete(&self, status: &str) {
            for transfer in self.state.lock().unwrap()["snapshot"]["transfers"]
                .as_array_mut()
                .unwrap()
            {
                transfer["status"] = json!(status);
                transfer["transferredBytes"] = json!(8);
            }
        }
        fn ready(&self, paired: bool, online: bool) {
            let mut state = self.state.lock().unwrap();
            state["snapshot"]["peers"][0]["paired"] = json!(paired);
            state["snapshot"]["peers"][0]["online"] = json!(online);
        }
    }
    impl Backend for FakeBackend {
        fn snapshot(&self) -> Result<Value, String> {
            if self.snapshot_error.load(Ordering::SeqCst) {
                Err("disconnected".into())
            } else {
                Ok(self.state.lock().unwrap().clone())
            }
        }
        fn send(&self, peer: &str, path: &std::path::Path) -> Result<String, SendError> {
            if let Some(gate) = &self.gate {
                let (lock, cv) = &**gate;
                let mut state = lock.lock().unwrap();
                state.0 = true;
                cv.notify_all();
                while !state.1 {
                    state = cv.wait(state).unwrap();
                }
            }
            if let Some(error) = self.send_error.lock().unwrap().take() {
                return Err(error);
            }
            let mut sent = self.sent.lock().unwrap();
            let id = format!("owned-{}", sent.len());
            sent.push((peer.to_owned(), path.to_owned()));
            self.state.lock().unwrap()["snapshot"]["transfers"].as_array_mut().unwrap().push(json!({"id":id,"peerId":peer,"direction":"send","status":"hashing","totalBytes":8,"transferredBytes":0}));
            Ok(id)
        }
        fn cancel(&self, id: &str) -> Result<(), String> {
            self.cancelled.lock().unwrap().push(id.to_owned());
            let terminal = if self.complete_on_cancel.load(Ordering::SeqCst) {
                "complete"
            } else {
                "cancelled"
            };
            for transfer in self.state.lock().unwrap()["snapshot"]["transfers"]
                .as_array_mut()
                .unwrap()
            {
                if transfer["id"] == id {
                    transfer["status"] = json!(terminal);
                    if terminal == "complete" {
                        transfer["transferredBytes"] = json!(8);
                    }
                }
            }
            Ok(())
        }
    }
    fn files(count: usize) -> (tempfile::TempDir, Vec<PathBuf>) {
        let dir = tempfile::tempdir().unwrap();
        let paths = (0..count)
            .map(|i| {
                let path = dir.path().join(format!("photo-{i}.jpg"));
                std::fs::write(&path, b"12345678").unwrap();
                path
            })
            .collect();
        (dir, paths)
    }
    fn start(queue: &Arc<Queue>, paths: Vec<PathBuf>) -> String {
        let picker = queue
            .reserve("verified-phone".into(), "Phone".into())
            .unwrap();
        queue.start(&picker, paths).unwrap().batch.unwrap().id
    }

    #[test]
    fn only_native_paths_stay_in_queue_and_recipient_stays_fixed() {
        let backend = FakeBackend::new();
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(2);
        let id = start(&queue, paths.clone());
        assert!(queue.step(&id));
        assert_eq!(
            backend.sent.lock().unwrap()[0],
            ("verified-phone".into(), paths[0].clone())
        );
        assert!(queue.step(&id));
        assert_eq!(backend.sent.lock().unwrap().len(), 1);
        backend.complete("complete");
        assert!(queue.step(&id));
        assert_eq!(
            backend.sent.lock().unwrap()[1],
            ("verified-phone".into(), paths[1].clone())
        );
        backend.complete("complete");
        assert!(!queue.step(&id));
        let envelope = queue.snapshot();
        assert_eq!(envelope.batch.as_ref().unwrap().status, "complete");
        let serialized = serde_json::to_string(&envelope).unwrap();
        assert!(!serialized.contains(&paths[0].to_string_lossy().replace('\\', "\\\\")));
        assert!(!serialized.contains("paths"));
    }
    #[test]
    fn a_dropped_folder_is_queued_whole_and_sent_by_its_path() {
        let backend = FakeBackend::new();
        let queue = Queue::new(backend.clone());
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("Holiday");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("beach.jpg"), b"12345678").unwrap();
        let id = start(&queue, vec![folder.clone()]);
        let item = queue.snapshot().batch.unwrap().items[0].clone();
        assert_eq!(
            (item.file_name.as_str(), item.status.as_str()),
            ("Holiday", "waiting")
        );
        assert!(queue.step(&id));
        assert_eq!(
            backend.sent.lock().unwrap()[0],
            ("verified-phone".into(), folder)
        );
        backend.complete("complete");
        assert!(!queue.step(&id));
        assert_eq!(queue.snapshot().batch.unwrap().status, "complete");
    }
    #[test]
    fn picker_is_exclusive_bounded_and_one_use_with_release_on_drop() {
        let backend = FakeBackend::new();
        let queue = Queue::new(backend);
        let (_dir, paths) = files(MAX_FILES + 1);
        let picker = queue
            .reserve("verified-phone".into(), "Phone".into())
            .unwrap();
        assert!(queue.reserve("other".into(), "Other".into()).is_err());
        assert!(queue.start(&picker, paths.clone()).is_err());
        drop(picker);
        assert!(!queue.snapshot().picking);
        let picker = queue
            .reserve("verified-phone".into(), "Phone".into())
            .unwrap();
        queue.start(&picker, paths[..MAX_FILES].to_vec()).unwrap();
        assert!(queue.start(&picker, paths[..1].to_vec()).is_err());
        assert!(queue.reserve("other".into(), "Other".into()).is_err());
    }
    #[test]
    fn cancellation_before_dispatch_releases_every_pending_path() {
        let backend = FakeBackend::new();
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(3);
        let id = start(&queue, paths);
        let receipt = queue.cancel(&id).unwrap();
        assert!(receipt
            .batch
            .unwrap()
            .items
            .iter()
            .all(|i| i.status == "cancelled"));
        assert!(!queue.step(&id));
        assert!(backend.sent.lock().unwrap().is_empty());
    }
    #[test]
    fn cancellation_during_handoff_owns_and_cancels_newly_dispatched_job() {
        let gate = Arc::new((Mutex::new((false, false)), Condvar::new()));
        let backend = FakeBackend::with_gate(Some(gate.clone()));
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(2);
        let id = start(&queue, paths);
        let worker = {
            let queue = queue.clone();
            let id = id.clone();
            std::thread::spawn(move || queue.step(&id))
        };
        {
            let (lock, cv) = &*gate;
            let mut state = lock.lock().unwrap();
            while !state.0 {
                state = cv.wait(state).unwrap();
            }
        }
        let cancel = {
            let queue = queue.clone();
            let id = id.clone();
            std::thread::spawn(move || queue.cancel(&id).unwrap())
        };
        {
            let (lock, cv) = &*gate;
            lock.lock().unwrap().1 = true;
            cv.notify_all();
        }
        worker.join().unwrap();
        let receipt = cancel.join().unwrap();
        assert_eq!(*backend.cancelled.lock().unwrap(), vec!["owned-0"]);
        assert_eq!(backend.sent.lock().unwrap().len(), 1);
        assert!(receipt
            .batch
            .unwrap()
            .items
            .iter()
            .all(|i| i.status == "cancelled"));
        assert!(!queue.step(&id));
    }
    #[test]
    fn completion_can_win_cancellation_and_is_not_relabelled_cancelled() {
        let backend = FakeBackend::new();
        backend.complete_on_cancel.store(true, Ordering::SeqCst);
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(1);
        let id = start(&queue, paths);
        queue.step(&id);
        let receipt = queue.cancel(&id).unwrap().batch.unwrap();
        assert_eq!(receipt.status, "complete");
        assert_eq!(receipt.items[0].status, "complete");
    }
    #[test]
    fn individual_file_cancellation_skips_it_and_continues_the_batch() {
        let backend = FakeBackend::new();
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(2);
        let id = start(&queue, paths);
        assert!(queue.step(&id));
        backend.cancel("owned-0").unwrap();
        assert!(queue.step(&id));
        assert_eq!(backend.sent.lock().unwrap().len(), 2);
        backend.complete("complete");
        assert!(!queue.step(&id));
        let receipt = queue.snapshot().batch.unwrap();
        assert_eq!(receipt.items[0].status, "cancelled");
        assert_eq!(receipt.items[1].status, "complete");
        assert_eq!(receipt.status, "partial");
    }
    #[test]
    fn capacity_waits_for_four_outgoing_or_sixteen_global_without_losing_paths() {
        for (count, direction) in [(4, "send"), (16, "receive")] {
            let backend = FakeBackend::new();
            backend.state.lock().unwrap()["snapshot"]["transfers"] = json!((0..count)
                .map(|i| json!({"id":i.to_string(),"direction":direction,"status":"sending"}))
                .collect::<Vec<_>>());
            let queue = Queue::new(backend.clone());
            let (_dir, paths) = files(1);
            let id = start(&queue, paths);
            assert!(queue.step(&id));
            assert_eq!(queue.snapshot().batch.unwrap().status, "waiting");
            assert!(backend.sent.lock().unwrap().is_empty());
            backend.complete("complete");
            assert!(queue.step(&id));
            assert_eq!(backend.sent.lock().unwrap().len(), 1);
        }
    }
    #[test]
    fn capacity_race_rejection_waits_then_dispatches_once() {
        let backend = FakeBackend::new();
        *backend.send_error.lock().unwrap() =
            Some(SendError::Rejected("Too many active transfers".into()));
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(1);
        let id = start(&queue, paths);
        assert!(queue.step(&id));
        assert_eq!(queue.snapshot().batch.unwrap().status, "waiting");
        assert!(queue.step(&id));
        assert_eq!(backend.sent.lock().unwrap().len(), 1);
    }
    #[test]
    fn initial_and_later_unreadable_files_are_skipped_while_other_files_finish() {
        let backend = FakeBackend::new();
        let queue = Queue::new(backend.clone());
        let (_dir, mut paths) = files(4);
        std::fs::remove_file(&paths[0]).unwrap();
        let removed = paths[2].clone();
        let id = start(&queue, std::mem::take(&mut paths));
        assert_eq!(queue.snapshot().batch.unwrap().items[0].status, "failed");
        queue.step(&id);
        std::fs::remove_file(removed).unwrap();
        backend.complete("complete");
        assert!(queue.step(&id));
        assert_eq!(queue.snapshot().batch.unwrap().items[2].status, "failed");
        assert!(queue.step(&id));
        backend.complete("complete");
        assert!(!queue.step(&id));
        let batch = queue.snapshot().batch.unwrap();
        assert_eq!(batch.status, "partial");
        assert_eq!(
            batch
                .items
                .iter()
                .filter(|i| i.status == "complete")
                .count(),
            2
        );
        assert_eq!(backend.sent.lock().unwrap().len(), 2);
    }
    #[cfg(unix)]
    #[test]
    fn a_pending_file_replaced_by_a_fifo_does_not_block_cancel_or_snapshots() {
        use std::{ffi::CString, os::unix::ffi::OsStrExt, sync::mpsc};
        let backend = FakeBackend::new();
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(2);
        let id = start(&queue, paths.clone());
        std::fs::remove_file(&paths[0]).unwrap();
        let fifo = CString::new(paths[0].as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        let worker_queue = queue.clone();
        let worker_id = id.clone();
        let (done, result) = mpsc::channel();
        let worker = std::thread::spawn(move || done.send(worker_queue.step(&worker_id)).unwrap());
        assert!(result
            .recv_timeout(Duration::from_secs(2))
            .expect("FIFO selection must not wait for a writer"));
        worker.join().unwrap();
        assert_eq!(queue.snapshot().batch.unwrap().items[0].status, "failed");
        let stopped = queue.cancel(&id).unwrap().batch.unwrap();
        assert_eq!(stopped.items[1].status, "cancelled");
        assert!(backend.sent.lock().unwrap().is_empty());
    }
    #[test]
    fn uncertain_dispatch_is_never_retried_or_called_a_known_failure() {
        let backend = FakeBackend::new();
        *backend.send_error.lock().unwrap() = Some(SendError::Uncertain(
            "Lost reply; check the receiving device.".into(),
        ));
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(2);
        let id = start(&queue, paths);
        assert!(!queue.step(&id));
        let batch = queue.snapshot().batch.unwrap();
        assert_eq!(batch.status, "interrupted");
        assert_eq!(batch.items[0].status, "interrupted");
        assert_eq!(batch.items[1].status, "cancelled");
        assert!(!queue.step(&id));
    }
    #[test]
    fn remote_rejection_stops_remaining_files_and_records_known_failure() {
        let backend = FakeBackend::new();
        *backend.send_error.lock().unwrap() = Some(SendError::Rejected(
            "Files are blocked by this device".into(),
        ));
        let queue = Queue::new(backend);
        let (_dir, paths) = files(2);
        let id = start(&queue, paths);
        assert!(!queue.step(&id));
        let batch = queue.snapshot().batch.unwrap();
        assert_eq!(batch.status, "stopped");
        assert_eq!(batch.items[0].status, "failed");
        assert_eq!(batch.items[1].status, "cancelled");
    }
    #[test]
    fn missing_owned_job_or_service_failure_is_interrupted_and_does_not_loop() {
        for missing in [true, false] {
            let backend = FakeBackend::new();
            let queue = Queue::new(backend.clone());
            let (_dir, paths) = files(2);
            let id = start(&queue, paths);
            queue.step(&id);
            if missing {
                backend.state.lock().unwrap()["snapshot"]["transfers"] = json!([]);
            } else {
                backend.snapshot_error.store(true, Ordering::SeqCst);
            }
            assert!(!queue.step(&id));
            let batch = queue.snapshot().batch.unwrap();
            assert_eq!(batch.status, "interrupted");
            assert_eq!(batch.items[0].status, "interrupted");
            assert_eq!(batch.items[1].status, "cancelled");
            assert!(!queue.step(&id));
        }
    }
    #[test]
    fn offline_selection_waits_without_republishing_then_sends_on_reconnect() {
        let backend = FakeBackend::new();
        backend.ready(true, false);
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(2);
        let id = start(&queue, paths);
        assert!(queue.step(&id));
        assert_eq!(queue.snapshot().batch.unwrap().status, "waiting_device");
        let revision = queue.snapshot().revision;
        assert!(queue.step(&id));
        assert_eq!(queue.snapshot().revision, revision);
        assert!(backend.sent.lock().unwrap().is_empty());
        backend.ready(true, true);
        assert!(queue.step(&id));
        assert_eq!(backend.sent.lock().unwrap().len(), 1);
        backend.complete("complete");
        backend.ready(true, false);
        assert!(queue.step(&id));
        assert_eq!(backend.sent.lock().unwrap().len(), 1);
        backend.ready(true, true);
        assert!(queue.step(&id));
        backend.complete("complete");
        assert!(!queue.step(&id));
        assert_eq!(queue.snapshot().batch.unwrap().status, "complete");
    }
    #[test]
    fn expired_selection_never_dispatches_even_if_the_device_reconnects() {
        let backend = FakeBackend::new();
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(2);
        let id = start(&queue, paths);
        queue
            .state
            .lock()
            .unwrap()
            .batch
            .as_mut()
            .unwrap()
            .expires_at = Instant::now();
        assert!(!queue.step(&id));
        let batch = queue.snapshot().batch.unwrap();
        assert_eq!(batch.status, "stopped");
        assert!(batch.items.iter().all(|file| file.status == "failed"));
        assert!(backend.sent.lock().unwrap().is_empty());
    }
    #[test]
    fn cancel_while_offline_prevents_later_dispatch() {
        let backend = FakeBackend::new();
        backend.ready(true, false);
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(2);
        let id = start(&queue, paths);
        assert!(queue.step(&id));
        queue.cancel(&id).unwrap();
        backend.ready(true, true);
        assert!(!queue.step(&id));
        assert!(backend.sent.lock().unwrap().is_empty());
        assert!(queue
            .snapshot()
            .batch
            .unwrap()
            .items
            .iter()
            .all(|file| file.status == "cancelled"));
    }
    #[test]
    fn trust_loss_stops_pending_files_and_old_worker_cannot_touch_next_batch() {
        let backend = FakeBackend::new();
        let queue = Queue::new(backend.clone());
        let (_dir, paths) = files(2);
        let first = start(&queue, paths.clone());
        backend.ready(false, false);
        assert!(!queue.step(&first));
        backend.ready(true, true);
        assert!(!queue.step(&first));
        let second = start(&queue, paths);
        assert!(queue.cancel(&first).is_err());
        assert!(!queue.step(&first));
        assert!(queue.step(&second));
        assert_eq!(backend.sent.lock().unwrap().len(), 1);
    }
}
