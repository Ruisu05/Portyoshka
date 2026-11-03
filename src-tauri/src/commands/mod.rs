pub mod core;
pub mod install;
pub mod launch;
pub mod mods;

use std::sync::MutexGuard;

use crate::error::{AppError, AppResult};
use crate::models::{LibraryEntry, PortConfig, UpdateCheckResult};
use crate::registry;
use crate::services::library;
use crate::state::AppState;

pub(crate) fn get_port_or_err(port_id: &str) -> AppResult<&'static PortConfig> {
    registry::get_port(port_id).ok_or_else(|| AppError::unknown(format!("Unknown port: {port_id}")))
}

pub(crate) fn lock_update_results(state: &AppState) -> MutexGuard<'_, Vec<UpdateCheckResult>> {
    state
        .update_results
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Runs blocking filesystem/DB work off the async runtime's worker threads.
/// `library_get` is polled while a game runs (28 DB reads plus a Steam
/// `shortcuts.vdf` parse) and uninstall deletes whole trees, so neither should
/// stall other IPC commands or event delivery.
pub(crate) async fn blocking<T, F>(work: F) -> AppResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> AppResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|err| AppError::unknown("A background task failed").with_detail(err.to_string()))?
}

pub(crate) fn get_library_entry(state: &AppState, port_id: &str) -> AppResult<LibraryEntry> {
    let update_results = lock_update_results(state).clone();
    library::build_library(state, &update_results)?
        .into_iter()
        .find(|entry| entry.port.id == port_id)
        .ok_or_else(|| AppError::unknown(format!("Unknown port: {port_id}")))
}
