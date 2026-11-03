use std::sync::{Arc, Mutex};

use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppErrorInfo, ErrorCode};
use crate::models::{InstallProgress, InstallStage, MainEvent};
use crate::state::AppState;

struct QueuedInstall {
    port_id: String,
    token: CancellationToken,
    reply: oneshot::Sender<Result<(), AppErrorInfo>>,
}

#[derive(Default)]
struct Inner {
    /// Port id currently being installed.
    current: Option<String>,
    queue: std::collections::VecDeque<QueuedInstall>,
    /// Cancellation tokens for both the running install and every queued one.
    tokens: std::collections::HashMap<String, CancellationToken>,
}

/// One-at-a-time install queue. `install_start` blocks (async) until its own
/// install has run, matching the Electron IPC behaviour where the promise
/// resolves when that port finishes, while progress flows over events.
pub struct InstallQueue {
    inner: Mutex<Inner>,
}

impl Default for InstallQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl InstallQueue {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::default()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn is_busy(&self, port_id: &str) -> bool {
        let inner = self.lock();
        inner.current.as_deref() == Some(port_id)
            || inner.queue.iter().any(|item| item.port_id == port_id)
    }

    pub fn cancel(&self, port_id: &str) -> Result<(), AppErrorInfo> {
        // Resolve "running or queued" in a single critical section: splitting
        // the checks lets `pump()` promote a queued port in between, which made
        // Cancel report success while the install kept running.
        let (running_token, removed) = {
            let mut inner = self.lock();
            if inner.current.as_deref() == Some(port_id) {
                (inner.tokens.get(port_id).cloned(), None)
            } else {
                let position = inner.queue.iter().position(|item| item.port_id == port_id);
                match position {
                    Some(position) => {
                        inner.tokens.remove(port_id);
                        (None, inner.queue.remove(position))
                    }
                    None => (None, None),
                }
            }
        };
        if let Some(token) = running_token {
            token.cancel();
            return Ok(());
        }
        if let Some(item) = removed {
            let _ = item.reply.send(Err(AppError::cancelled().info()));
        }
        Ok(())
    }

    pub async fn enqueue(
        self: &Arc<Self>,
        state: Arc<AppState>,
        port_id: String,
    ) -> Result<(), AppErrorInfo> {
        let (tx, rx) = oneshot::channel();
        let token = CancellationToken::new();

        let was_queued = {
            let mut inner = self.lock();
            if inner.current.as_deref() == Some(port_id.as_str())
                || inner.queue.iter().any(|item| item.port_id == port_id)
            {
                return Err(AppError::new(
                    ErrorCode::InstallBusy,
                    "An install for this port is already running",
                )
                .info());
            }
            let had_current = inner.current.is_some();
            inner.tokens.insert(port_id.clone(), token.clone());
            inner.queue.push_back(QueuedInstall {
                port_id: port_id.clone(),
                token,
                reply: tx,
            });
            had_current
        };

        if was_queued {
            state.emit(MainEvent::InstallProgress {
                progress: InstallProgress::new(port_id.clone(), InstallStage::Queued),
            });
        }

        self.pump(&state);
        rx.await
            .unwrap_or_else(|_| Err(AppError::cancelled().info()))
    }

    fn pump(self: &Arc<Self>, state: &Arc<AppState>) {
        let next = {
            let mut inner = self.lock();
            if inner.current.is_some() {
                return;
            }
            match inner.queue.pop_front() {
                Some(item) => {
                    inner.current = Some(item.port_id.clone());
                    Some(item)
                }
                None => None,
            }
        };
        let Some(item) = next else {
            return;
        };

        let queue = Arc::clone(self);
        let app_state = Arc::clone(state);
        tauri::async_runtime::spawn(async move {
            let result =
                crate::services::installer::install_port(&app_state, &item.port_id, &item.token)
                    .await;

            if let Ok(installed) = &result {
                let mut update_results = app_state
                    .update_results
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                for entry in update_results.iter_mut() {
                    if entry.port_id == item.port_id {
                        entry.installed_version = Some(installed.version.clone());
                        entry.has_update = false;
                    }
                }
            }

            {
                let mut inner = queue.lock();
                inner.current = None;
                inner.tokens.remove(&item.port_id);
            }
            let _ = item
                .reply
                .send(result.map(|_| ()).map_err(|err| err.info()));
            queue.pump(&app_state);
        });
    }
}
