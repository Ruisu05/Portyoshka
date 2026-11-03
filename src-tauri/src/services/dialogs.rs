use std::path::PathBuf;

use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

use crate::error::{AppError, AppResult};

fn filter_name(extensions: &[String]) -> (String, Vec<String>) {
    let cleaned: Vec<String> = extensions
        .iter()
        .map(|extension| extension.trim_start_matches('.').to_string())
        .collect();
    let name = if extensions.is_empty() {
        "All files".to_string()
    } else {
        "Supported files".to_string()
    };
    (name, cleaned)
}

/// Converts the dialog plugin's file handle into a plain string path.
fn path_to_string(path: tauri_plugin_dialog::FilePath) -> String {
    path.to_string()
}

pub async fn pick_directory(app: &AppHandle) -> AppResult<Option<String>> {
    let app = app.clone();
    let picked = tauri::async_runtime::spawn_blocking(move || {
        app.dialog()
            .file()
            .set_title("Choose a folder")
            .blocking_pick_folder()
    })
    .await
    .map_err(|err| AppError::unknown("Dialog failed").with_detail(err.to_string()))?;
    Ok(picked.map(path_to_string))
}

pub async fn pick_file(
    app: &AppHandle,
    title: &str,
    extensions: &[String],
) -> AppResult<Option<String>> {
    let app = app.clone();
    let title = title.to_string();
    let (filter, exts) = filter_name(extensions);
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app.dialog().file().set_title(title);
        if !exts.is_empty() {
            dialog = dialog.add_filter(
                &filter,
                &exts.iter().map(String::as_str).collect::<Vec<_>>(),
            );
        }
        dialog.blocking_pick_file()
    })
    .await
    .map_err(|err| AppError::unknown("Dialog failed").with_detail(err.to_string()))?;
    Ok(picked.map(path_to_string))
}

pub async fn save_file(
    app: &AppHandle,
    title: &str,
    default_name: &str,
    extensions: &[String],
) -> AppResult<Option<String>> {
    let app = app.clone();
    let title = title.to_string();
    let default_name = default_name.to_string();
    let (filter, exts) = filter_name(extensions);
    let picked = tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = app
            .dialog()
            .file()
            .set_title(title)
            .set_file_name(default_name);
        if !exts.is_empty() {
            dialog = dialog.add_filter(
                &filter,
                &exts.iter().map(String::as_str).collect::<Vec<_>>(),
            );
        }
        dialog.blocking_save_file()
    })
    .await
    .map_err(|err| AppError::unknown("Dialog failed").with_detail(err.to_string()))?;
    Ok(picked.map(path_to_string))
}

/// Resolves a user-supplied path to an absolute path buffer.
pub fn to_pathbuf(path: &str) -> PathBuf {
    PathBuf::from(path)
}
