// SPDX-License-Identifier: GPL-3.0-only
//! The main webview owns one cancellable stream. Reloading replaces it; closing
//! releases it without depending on another daemon event or a JavaScript cleanup.
use std::sync::Mutex;
use tauri::async_runtime::JoinHandle;

#[derive(Default)]
pub struct Subscriptions(Mutex<Option<(String, JoinHandle<()>)>>);

impl Subscriptions {
    pub fn replace(&self, id: String, start: impl FnOnce() -> JoinHandle<()>) {
        let mut current = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((_, task)) = current.take() {
            task.abort();
        }
        *current = Some((id, start()));
    }

    pub fn stop(&self, id: Option<&str>) {
        let mut current = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if current
            .as_ref()
            .is_some_and(|(active, _)| id.is_none_or(|id| id == active))
        {
            if let Some((_, task)) = current.take() {
                task.abort();
            }
        }
    }
}

impl Drop for Subscriptions {
    fn drop(&mut self) {
        self.stop(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn pending() -> (JoinHandle<()>, std::sync::mpsc::Receiver<()>) {
        struct Closed(std::sync::mpsc::Sender<()>);
        impl Drop for Closed {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }
        let (closed, received) = std::sync::mpsc::channel();
        let guard = Closed(closed);
        let task = tauri::async_runtime::spawn(async move {
            let _guard = guard;
            std::future::pending::<()>().await;
        });
        (task, received)
    }

    #[test]
    fn replacement_cleanup_and_window_close_release_quiet_streams() {
        let subscriptions = Subscriptions::default();
        let (first, first_closed) = pending();
        subscriptions.replace("first".into(), || first);
        let (second, second_closed) = pending();
        subscriptions.replace("second".into(), || second);
        first_closed.recv_timeout(Duration::from_secs(2)).unwrap();
        // A delayed cleanup from an old effect must not cancel its replacement.
        subscriptions.stop(Some("first"));
        assert!(second_closed.try_recv().is_err());
        subscriptions.stop(None);
        second_closed.recv_timeout(Duration::from_secs(2)).unwrap();
        let (third, third_closed) = pending();
        subscriptions.replace("third".into(), || third);
        subscriptions.stop(Some("third"));
        third_closed.recv_timeout(Duration::from_secs(2)).unwrap();
    }
}
