//! Port uninstall, ported from `src/main/services/uninstall.ts` on `main`.

use std::path::{Path, PathBuf};

use crate::db::now_ms;
use crate::error::{AppError, AppResult};
use crate::models::PortConfig;
use crate::paths::normalize_path;
use crate::services::user_files;
use crate::state::AppState;

/// Removes a port's install directory (optionally backing up user files first)
/// and clears its install/ROM records.
pub fn uninstall_port(state: &AppState, port: &PortConfig, keep_settings: bool) -> AppResult<()> {
    let installed = state
        .db
        .get_installed(&port.id)
        .ok_or_else(|| AppError::unknown(format!("{} is not installed", port.display_name)))?;
    let install_dir = absolute_path(Path::new(&installed.install_path));

    let protected_dirs = [
        absolute_path(&state.root_install_dir()),
        absolute_path(&state.home_dir),
        absolute_path(&state.paths.data_dir),
    ];
    if protected_dirs
        .iter()
        .any(|protected| same_path(protected, &install_dir))
    {
        return Err(AppError::unknown(format!(
            "Refusing to delete {} — it is a protected directory. \
             Reset the port’s directory override in Settings first.",
            install_dir.display()
        )));
    }

    if !install_dir.exists() {
        state.db.remove_installed(&port.id);
        state.db.unlink_port_rom(&port.id);
        return Ok(());
    }

    let port_backups_dir = state.paths.data_dir.join("backups").join(&port.id);
    if keep_settings && !port.preserve_on_update.is_empty() {
        let backup_dir = port_backups_dir.join(format!("{}-{}", installed.version, now_ms()));
        for rel in user_files::collect_user_files(&install_dir, &port.preserve_on_update) {
            let source = install_dir.join(&rel);
            let target = backup_dir.join(&rel);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::copy(&source, &target)?;
        }
    } else {
        let _ = std::fs::remove_dir_all(&port_backups_dir);
    }

    std::fs::remove_dir_all(&install_dir)?;
    state.db.remove_installed(&port.id);
    state.db.unlink_port_rom(&port.id);
    Ok(())
}

/// `path.resolve` equivalent: make the path absolute (against the process CWD)
/// and remove `.` / `..` segments so protected-directory comparisons work.
fn absolute_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    normalize_path(&absolute)
}

fn same_path(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        left.to_string_lossy()
            .eq_ignore_ascii_case(&right.to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{absolute_path, same_path};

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
