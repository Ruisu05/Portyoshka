//! Port uninstall, ported from `src/main/services/uninstall.ts` on `main`.

use std::path::Path;

use crate::db::now_ms;
use crate::error::{AppError, AppResult};
use crate::models::PortConfig;
use crate::paths;
use crate::services::installer;
use crate::services::user_files;
use crate::state::AppState;

/// Removes a port's install directory (optionally backing up user files first)
/// and clears its install/ROM records.
pub fn uninstall_port(state: &AppState, port: &PortConfig, keep_settings: bool) -> AppResult<()> {
    let installed = state
        .db
        .get_installed(&port.id)
        .ok_or_else(|| AppError::unknown(format!("{} is not installed", port.display_name)))?;
    let install_dir = paths::absolute_path(Path::new(&installed.install_path));

    // Refuse shared/sensitive directories (install root, home, app data or
    // another port's install dir); deleting those would take unrelated data
    // with it.
    installer::ensure_install_dir_is_private(state, &port.id, &install_dir)?;

    if !install_dir.exists() {
        state.db.remove_installed(&port.id)?;
        state.db.unlink_port_rom(&port.id)?;
        return Ok(());
    }

    let port_backups_dir = state.paths.data_dir.join("backups").join(&port.id);
    if keep_settings && !port.preserve_on_update.is_empty() {
        let backup_dir = port_backups_dir.join(format!("{}-{}", installed.version, now_ms()));
        let executable_dir = Path::new(&installed.executable_path)
            .parent()
            .map(paths::absolute_path);
        // When the port's executable lives in a versioned subfolder
        // (`preserveOnUpdateRelativeToExecutable`), record where that folder was
        // so a reinstall of a differently-named release can restore the files
        // next to the new executable instead of stranding them.
        let executable_base = executable_dir
            .as_ref()
            .and_then(|dir| dir.strip_prefix(&install_dir).ok())
            .filter(|relative| !relative.as_os_str().is_empty())
            .map(paths::forward_slashes);
        let relative_to_executable = port
            .preserve_on_update_relative_to_executable
            .unwrap_or(false);
        let metadata = serde_json::json!({
            "relativeToExecutable": relative_to_executable,
            "exeBase": executable_base,
        });
        std::fs::create_dir_all(&backup_dir)?;
        for rel in user_files::collect_user_files(&install_dir, &port.preserve_on_update) {
            let source = install_dir.join(&rel);
            let target = backup_dir.join(&rel);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&source, &target)?;
        }
        // Write the bookkeeping file last so a staged user file can never
        // overwrite it.
        std::fs::write(
            backup_dir.join("backup.json"),
            serde_json::to_vec_pretty(&metadata).unwrap_or_default(),
        )?;
    } else {
        let _ = std::fs::remove_dir_all(&port_backups_dir);
    }

    std::fs::remove_dir_all(&install_dir)?;
    state.db.remove_installed(&port.id)?;
    state.db.unlink_port_rom(&port.id)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use crate::paths::{absolute_path, same_path};

    #[test]
    fn resolves_relative_paths_without_escaping() {
        let resolved = absolute_path(Path::new("some/../dir"));
        assert!(resolved.is_absolute());
        assert!(resolved.ends_with("dir"));

        let nested = absolute_path(Path::new("a/../b/./c"));
        assert!(nested.ends_with("b/c"));
    }

    #[test]
    fn compares_paths() {
        assert!(same_path(Path::new("a/b"), Path::new("a/b")));
        assert!(!same_path(Path::new("a/b"), Path::new("a/c")));
    }
}
