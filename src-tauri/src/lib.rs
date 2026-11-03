pub mod commands;
pub mod db;
pub mod error;
pub mod install_queue;
pub mod models;
pub mod paths;
pub mod process;
pub mod registry;
pub mod services;
pub mod state;

use std::sync::Arc;

use tauri::{Emitter, Manager};

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let state = state::AppState::init(&handle)?;
            app.manage(Arc::new(state));
            Ok(())
        })
        .on_window_event(|window, event| {
            // The renderer uses this to switch the maximize/restore button.
            if let tauri::WindowEvent::Resized(_) = event {
                if let Ok(maximized) = window.is_maximized() {
                    let _ = window.emit("portyoshka:windowState", maximized);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::core::library_get,
            commands::core::catalog_get,
            commands::core::port_show_folder,
            commands::core::port_open_repo,
            commands::core::shell_open_external,
            commands::core::settings_get,
            commands::core::settings_set,
            commands::core::settings_set_port_dir_override,
            commands::core::dialog_pick_directory,
            commands::core::window_minimize,
            commands::core::window_toggle_maximize,
            commands::core::window_close,
            commands::core::window_is_maximized,
            commands::install::install_start,
            commands::install::install_cancel,
            commands::install::uninstall_start,
            commands::install::updates_check,
            commands::install::rom_pick,
            commands::install::rom_import,
            commands::install::rom_status,
            commands::launch::launch_start,
            commands::launch::launch_stop,
            commands::launch::log_export,
            commands::mods::mods_get,
            commands::mods::mods_install,
            commands::mods::mods_uninstall,
            commands::mods::steam_add_shortcut,
            commands::mods::steam_remove_shortcut,
            commands::mods::update_install,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Portyoshka");
}
