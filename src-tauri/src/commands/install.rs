//! Install queue / uninstall / ROM / update-check commands.
//! Implemented by the lifecycle port (see `src/main/ipc.ts` on `main`).

use std::path::Path;
use std::sync::Arc;

use tauri::State;

use crate::commands::{get_library_entry, get_port_or_err};
use crate::error::{AppError, AppErrorInfo, ErrorCode};
use crate::models::{RomStatus, UpdateCheckResponse};
use crate::services::{dialogs, rom_library, uninstall, updater};
use crate::state::AppState;

#[tauri::command]
pub async fn install_start(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<(), AppErrorInfo> {
    let app_state = Arc::clone(state.inner());
    state.install.clone().enqueue(app_state, port_id).await
}

#[tauri::command]
pub async fn install_cancel(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<(), AppErrorInfo> {
    state.install.cancel(&port_id)
}

#[tauri::command]
pub async fn uninstall_start(
    state: State<'_, Arc<AppState>>,
    port_id: String,
    keep_settings: bool,
) -> Result<(), AppErrorInfo> {
    if state.launch.is_running(&port_id) {
        return Err(AppError::new(
            ErrorCode::AlreadyRunning,
            "Stop the game before uninstalling it",
        )
        .info());
    }
    if state.install.is_busy(&port_id) {
        return Err(AppError::new(
            ErrorCode::InstallBusy,
            "Wait for the current install to finish first",
        )
        .info());
    }
    let port = get_port_or_err(&port_id)?;
    let app_state = Arc::clone(state.inner());
    // Removing an install tree can take a while: keep it off the async workers.
    crate::commands::blocking(move || uninstall::uninstall_port(&app_state, port, keep_settings))
        .await?;
    Ok(())
}

#[tauri::command]
pub async fn updates_check(
    state: State<'_, Arc<AppState>>,
    force: Option<bool>,
) -> Result<UpdateCheckResponse, AppErrorInfo> {
    let force = force.unwrap_or(false);
    let ports = updater::check_for_updates(&state, force).await;
    {
        let mut stored = state
            .update_results
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *stored = ports.clone();
    }
    let self_update = updater::check_for_self_update(&state, force).await;
    Ok(UpdateCheckResponse { ports, self_update })
}

#[tauri::command]
pub async fn rom_pick(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<RomStatus, AppErrorInfo> {
    let port = get_port_or_err(&port_id)?;
    let title = format!("Select your {} ROM", port.display_name);
    let extensions = port.rom.accepted_extensions.clone();
    let picked = dialogs::pick_file(&state.app, &title, &extensions).await?;
    let Some(file_path) = picked else {
        return Err(AppError::new(ErrorCode::Cancelled, "No file selected").info());
    };
    let status = rom_library::import_rom_for_port(&state, port, Path::new(&file_path)).await?;
    Ok(status)
}

#[tauri::command]
pub async fn rom_import(
    state: State<'_, Arc<AppState>>,
    port_id: String,
    file_path: String,
) -> Result<RomStatus, AppErrorInfo> {
    let port = get_port_or_err(&port_id)?;
    let status = rom_library::import_rom_for_port(&state, port, Path::new(&file_path)).await?;
    Ok(status)
}

#[tauri::command]
pub async fn rom_status(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<RomStatus, AppErrorInfo> {
    // `ipc.ts` looks the entry up in the built library, which also rejects
    // ports that are not visible on this platform.
    let app_state = Arc::clone(state.inner());
    let entry = crate::commands::blocking(move || get_library_entry(&app_state, &port_id)).await?;
    Ok(entry.rom_status)
}
