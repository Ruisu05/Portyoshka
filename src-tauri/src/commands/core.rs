//! Core commands: library, catalog, settings, dialogs, shell integration and
//! window controls. Mirrors the Electron `ipc.ts` handlers of the same names.

use std::sync::Arc;

use tauri::{AppHandle, State, WebviewWindow};
use tauri_plugin_opener::OpenerExt;

use crate::commands::{get_port_or_err, lock_update_results};
use crate::error::{AppError, AppErrorInfo};
use crate::models::{LibraryEntry, PortConfig, SettingsData, SettingsPatch};
use crate::services::{dialogs, library, settings};
use crate::state::AppState;

#[tauri::command]
pub async fn library_get(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<LibraryEntry>, AppErrorInfo> {
    let app_state = Arc::clone(state.inner());
    crate::commands::blocking(move || {
        let update_results = lock_update_results(&app_state).clone();
        library::build_library(&app_state, &update_results)
    })
    .await
    .map_err(Into::into)
}

#[tauri::command]
pub async fn catalog_get(state: State<'_, Arc<AppState>>) -> Result<Vec<PortConfig>, AppErrorInfo> {
    let app_state = Arc::clone(state.inner());
    crate::commands::blocking(move || library::build_catalog(&app_state))
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn port_show_folder(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<(), AppErrorInfo> {
    let installed = state
        .db
        .get_installed(&port_id)
        .ok_or_else(|| AppError::unknown("This port is not installed").info())?;
    let install_path = std::path::PathBuf::from(&installed.install_path);
    if !install_path.exists() {
        return Err(AppError::unknown(format!(
            "The install folder is missing: {}",
            installed.install_path
        ))
        .info());
    }
    state
        .app
        .opener()
        .open_path(installed.install_path.clone(), None::<&str>)
        .map_err(|err| {
            AppError::unknown("Could not open the folder")
                .with_detail(err.to_string())
                .info()
        })?;
    Ok(())
}

#[tauri::command]
pub async fn port_open_repo(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<(), AppErrorInfo> {
    let port = get_port_or_err(&port_id)?;
    let base = match port.repo_host {
        Some(crate::models::RepoHost::Gitlab) => "https://gitlab.com/",
        _ => "https://github.com/",
    };
    let url = format!("{base}{}", port.repo);
    state
        .app
        .opener()
        .open_url(url, None::<&str>)
        .map_err(|err| {
            AppError::unknown("Could not open the repository")
                .with_detail(err.to_string())
                .info()
        })?;
    Ok(())
}

#[tauri::command]
pub async fn shell_open_external(
    state: State<'_, Arc<AppState>>,
    url: String,
) -> Result<(), AppErrorInfo> {
    let lower = url.to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(AppError::unknown("Invalid link").info());
    }
    state
        .app
        .opener()
        .open_url(url, None::<&str>)
        .map_err(|err| {
            AppError::unknown("Could not open the link")
                .with_detail(err.to_string())
                .info()
        })?;
    Ok(())
}

#[tauri::command]
pub async fn settings_get(state: State<'_, Arc<AppState>>) -> Result<SettingsData, AppErrorInfo> {
    Ok(state.settings_data())
}

#[tauri::command]
pub async fn settings_set(
    state: State<'_, Arc<AppState>>,
    patch: SettingsPatch,
) -> Result<SettingsData, AppErrorInfo> {
    let store = settings::set_settings(&state.db, &state.default_root_install_dir, &patch);
    Ok(settings::to_settings_data(store, env!("CARGO_PKG_VERSION")))
}

#[tauri::command]
pub async fn settings_set_port_dir_override(
    state: State<'_, Arc<AppState>>,
    port_id: String,
    dir: Option<String>,
) -> Result<SettingsData, AppErrorInfo> {
    let store = settings::set_port_dir_override(
        &state.db,
        &state.default_root_install_dir,
        &port_id,
        dir.as_deref(),
    );
    Ok(settings::to_settings_data(store, env!("CARGO_PKG_VERSION")))
}

#[tauri::command]
pub async fn dialog_pick_directory(app: AppHandle) -> Result<Option<String>, AppErrorInfo> {
    dialogs::pick_directory(&app).await.map_err(Into::into)
}

#[tauri::command]
pub async fn window_minimize(window: WebviewWindow) -> Result<(), AppErrorInfo> {
    window.minimize().map_err(|err| {
        AppError::unknown("Could not minimize the window")
            .with_detail(err.to_string())
            .info()
    })
}

#[tauri::command]
pub async fn window_toggle_maximize(window: WebviewWindow) -> Result<(), AppErrorInfo> {
    let maximized = window.is_maximized().unwrap_or(false);
    let result = if maximized {
        window.unmaximize()
    } else {
        window.maximize()
    };
    result.map_err(|err| {
        AppError::unknown("Could not resize the window")
            .with_detail(err.to_string())
            .info()
    })
}

#[tauri::command]
pub async fn window_close(window: WebviewWindow) -> Result<(), AppErrorInfo> {
    window.close().map_err(|err| {
        AppError::unknown("Could not close the window")
            .with_detail(err.to_string())
            .info()
    })
}

#[tauri::command]
pub async fn window_is_maximized(window: WebviewWindow) -> bool {
    window.is_maximized().unwrap_or(false)
}
