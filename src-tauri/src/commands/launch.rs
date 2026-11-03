//! Launch / stop / log export commands.

use std::sync::Arc;

use tauri::{AppHandle, State};

use crate::commands::get_library_entry;
use crate::error::{AppError, AppErrorInfo};
use crate::services::dialogs;
use crate::state::AppState;

#[tauri::command]
pub async fn launch_start(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<(), AppErrorInfo> {
    let entry = get_library_entry(&state, &port_id)?;
    let port = entry.port.clone();
    state.launch.launch(&port, &entry).await.map_err(Into::into)
}

#[tauri::command]
pub async fn launch_stop(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<(), AppErrorInfo> {
    state.launch.stop(&port_id);
    Ok(())
}

#[tauri::command]
pub async fn log_export(
    app: AppHandle,
    port_id: String,
    content: String,
) -> Result<Option<String>, AppErrorInfo> {
    let picked = dialogs::save_file(
        &app,
        "Export game output",
        &format!("portyoshka-{port_id}.log"),
        &["log".to_string(), "txt".to_string()],
    )
    .await?;
    let Some(path) = picked else {
        return Ok(None);
    };
    tokio::fs::write(&path, content).await.map_err(|err| {
        AppError::unknown("Could not save the log file")
            .with_detail(err.to_string())
            .info()
    })?;
    Ok(Some(path))
}
