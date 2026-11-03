//! Mods, Steam shortcuts and self-update commands.
//!
//! Thin IPC wrappers around the services, mirroring the Electron `ipc.ts`
//! handlers: port/install validation happens here, the services own behaviour.

use std::path::PathBuf;
use std::sync::Arc;

use base64::Engine as _;
use tauri::State;

use crate::commands::{get_library_entry, get_port_or_err};
use crate::error::{AppError, AppErrorInfo};
use crate::models::{ModCatalog, PortConfig};
use crate::services::{mods, self_update, steam};
use crate::state::AppState;

/// The Electron `installedPortFor` helper: unknown port, then missing mod
/// support, then not installed.
fn mod_port_or_err(
    state: &AppState,
    port_id: &str,
) -> Result<(PortConfig, crate::models::InstalledPort), AppError> {
    let port = get_port_or_err(port_id)?;
    if port.mods.is_none() {
        return Err(AppError::unknown("This port has no mod support"));
    }
    let installed = state
        .db
        .get_installed(port_id)
        .ok_or_else(|| AppError::unknown("This port is not installed"))?;
    Ok((port.clone(), installed))
}

fn decode_icon_data(icon_data: &str) -> Result<Option<Vec<u8>>, AppError> {
    let trimmed = icon_data.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    // Accept a data URL as well as a bare base64 payload.
    let payload = match trimmed.strip_prefix("data:") {
        Some(rest) => rest
            .split_once(',')
            .map(|(_, payload)| payload)
            .unwrap_or(rest),
        None => trimmed,
    };
    let cleaned: String = payload
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    if cleaned.is_empty() {
        return Ok(None);
    }
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(&cleaned)
        .or_else(|_| base64::engine::general_purpose::STANDARD_NO_PAD.decode(&cleaned));
    match decoded {
        Ok(bytes) => Ok(Some(bytes)),
        Err(_) => Err(AppError::unknown("Invalid icon data")),
    }
}

fn save_shortcut_icon(
    state: &AppState,
    port_id: &str,
    icon_data: &str,
) -> Result<Option<PathBuf>, AppError> {
    let Some(bytes) = decode_icon_data(icon_data)? else {
        return Ok(None);
    };
    let icon_path = state
        .paths
        .data_dir
        .join("icons")
        .join(format!("{port_id}.png"));
    if let Some(parent) = icon_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| AppError::io("Could not create the icons folder", err))?;
    }
    std::fs::write(&icon_path, bytes)
        .map_err(|err| AppError::io("Could not save the shortcut icon", err))?;
    Ok(Some(icon_path))
}

#[tauri::command]
pub async fn mods_get(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<ModCatalog, AppErrorInfo> {
    let state = Arc::clone(state.inner());
    let (port, installed) = mod_port_or_err(&state, &port_id)?;
    mods::get_mods(&state, &port, &installed)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn mods_install(
    state: State<'_, Arc<AppState>>,
    port_id: String,
    mod_id: String,
) -> Result<ModCatalog, AppErrorInfo> {
    let state = Arc::clone(state.inner());
    let (port, installed) = mod_port_or_err(&state, &port_id)?;
    mods::install_mod(&state, &port, &installed, &mod_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn mods_uninstall(
    state: State<'_, Arc<AppState>>,
    port_id: String,
    mod_id: String,
) -> Result<ModCatalog, AppErrorInfo> {
    let state = Arc::clone(state.inner());
    let (port, installed) = mod_port_or_err(&state, &port_id)?;
    mods::uninstall_mod(&state, &port, &installed, &mod_id)
        .await
        .map_err(Into::into)
}

#[tauri::command]
pub async fn steam_add_shortcut(
    state: State<'_, Arc<AppState>>,
    port_id: String,
    icon_data: Option<String>,
) -> Result<String, AppErrorInfo> {
    let state = Arc::clone(state.inner());
    let lookup_state = Arc::clone(&state);
    let lookup_id = port_id.clone();
    let entry =
        crate::commands::blocking(move || get_library_entry(&lookup_state, &lookup_id)).await?;
    let installed = entry
        .installed
        .clone()
        .ok_or_else(|| AppError::unknown("This port is not installed"))?;

    // The icon is written before touching Steam, like the Electron handler.
    let icon_path = match icon_data.as_deref() {
        Some(data) => save_shortcut_icon(&state, &port_id, data)?,
        None => None,
    };

    let shortcut_file = steam::add_shortcut(
        state.platform,
        &state.home_dir,
        steam::AddSteamShortcutInput {
            app_name: entry.port.display_name.clone(),
            exe: installed.executable_path.clone(),
            start_dir: installed.install_path.clone(),
            icon_path,
        },
    )?;
    Ok(shortcut_file)
}

#[tauri::command]
pub async fn steam_remove_shortcut(
    state: State<'_, Arc<AppState>>,
    port_id: String,
) -> Result<(), AppErrorInfo> {
    let state = Arc::clone(state.inner());
    let lookup_state = Arc::clone(&state);
    let lookup_id = port_id.clone();
    let entry =
        crate::commands::blocking(move || get_library_entry(&lookup_state, &lookup_id)).await?;
    let installed = entry
        .installed
        .clone()
        .ok_or_else(|| AppError::unknown("This port is not installed"))?;

    steam::remove_shortcut(
        state.platform,
        &state.home_dir,
        &entry.port.display_name,
        &installed.executable_path,
    )?;

    // Match Electron's `fs.rmSync(iconPath, { force: true })`: a locked icon
    // file must not turn an otherwise successful shortcut removal into an error.
    let icon_path = state
        .paths
        .data_dir
        .join("icons")
        .join(format!("{port_id}.png"));
    let _ = std::fs::remove_file(&icon_path);
    Ok(())
}

#[tauri::command]
pub async fn update_install(state: State<'_, Arc<AppState>>) -> Result<(), AppErrorInfo> {
    let state = Arc::clone(state.inner());
    self_update::perform_self_update(&state)
        .await
        .map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_plain_base64_icons() {
        let bytes = decode_icon_data("aGVsbG8=")
            .expect("decode")
            .expect("bytes");
        assert_eq!(bytes, b"hello");
    }

    #[test]
    fn decodes_data_url_icons() {
        let bytes = decode_icon_data("data:image/png;base64,aGVsbG8=")
            .expect("decode")
            .expect("bytes");
        assert_eq!(bytes, b"hello");
    }

    #[test]
    fn treats_empty_icon_data_as_missing() {
        assert!(decode_icon_data("").expect("empty").is_none());
        assert!(decode_icon_data("   ").expect("empty").is_none());
    }

    #[test]
    fn rejects_invalid_icon_data() {
        let error = decode_icon_data("not-valid-base64!!!").expect_err("invalid");
        assert_eq!(error.code(), crate::error::ErrorCode::Unknown);
    }
}
