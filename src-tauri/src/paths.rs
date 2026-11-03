use std::path::{Path, PathBuf};

use crate::error::AppResult;

/// Filesystem locations the app owns, mirroring Electron's `userData` layout so
/// an existing `portyoshka.db` from the Electron release keeps working.
#[derive(Debug, Clone)]
pub struct AppPaths {
    pub data_dir: PathBuf,
    pub roms_dir: PathBuf,
    pub tmp_dir: PathBuf,
    pub db_file: PathBuf,
}

impl AppPaths {
    pub fn new(data_dir: PathBuf) -> AppResult<Self> {
        let roms_dir = data_dir.join("roms");
        let tmp_dir = data_dir.join("tmp");
        std::fs::create_dir_all(&roms_dir)?;
        std::fs::create_dir_all(&tmp_dir)?;
        let db_file = data_dir.join("portyoshka.db");
        Ok(Self {
            data_dir,
            roms_dir,
            tmp_dir,
            db_file,
        })
    }
}

pub fn home_dir() -> PathBuf {
    // On Windows the shell home is USERPROFILE (what Electron's
    // `app.getPath('home')` returned). Dev shells (Git Bash/MSYS/Cygwin) often
    // export a Unix-style HOME, so it must not win there.
    #[cfg(windows)]
    {
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            if !profile.is_empty() {
                return PathBuf::from(profile);
            }
        }
    }
    if let Some(home) = std::env::var_os("HOME") {
        if !home.is_empty() {
            return PathBuf::from(home);
        }
    }
    if let Some(profile) = std::env::var_os("USERPROFILE") {
        if !profile.is_empty() {
            return PathBuf::from(profile);
        }
    }
    PathBuf::from(".")
}

/// Electron used `app.getPath('userData')`: `%APPDATA%/Portyoshka` on Windows,
/// `~/Library/Application Support/Portyoshka` on macOS and
/// `$XDG_CONFIG_HOME/Portyoshka` (or `~/.config/Portyoshka`) on Linux.
pub fn user_data_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            if !appdata.is_empty() {
                return PathBuf::from(appdata).join("Portyoshka");
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        return home_dir()
            .join("Library")
            .join("Application Support")
            .join("Portyoshka");
    }
    #[cfg(target_os = "linux")]
    {
        if let Some(config) = std::env::var_os("XDG_CONFIG_HOME") {
            let config = PathBuf::from(config);
            if !config.as_os_str().is_empty() {
                return config.join("Portyoshka");
            }
        }
        return home_dir().join(".config").join("Portyoshka");
    }
    #[allow(unreachable_code)]
    home_dir().join(".portyoshka")
}

/// Default `rootInstallDir`: `~/Portyoshka`, same as the Electron build.
pub fn default_install_dir(home: &Path) -> PathBuf {
    home.join("Portyoshka")
}

/// Resolves `child` under `base`, rejecting any path that escapes `base`
/// (zip-slip guard shared by the installer and the mod installer).
pub fn safe_join(base: &Path, child: &str) -> AppResult<PathBuf> {
    let base = base.canonicalize().unwrap_or_else(|_| base.to_path_buf());
    let joined = base.join(child.replace('\\', "/"));
    let normalized = normalize_path(&joined);
    if normalized != base && !normalized.starts_with(&base) {
        return Err(crate::error::AppError::new(
            crate::error::ErrorCode::ExtractFailed,
            "Archive contains a path outside its destination and was rejected",
        )
        .with_detail(child));
    }
    Ok(normalized)
}

/// `path.resolve` equivalent: make the path absolute (against the process CWD)
/// and remove `.` / `..` segments.
pub fn absolute_path(path: &Path) -> PathBuf {
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    };
    normalize_path(&absolute)
}

/// Compares two paths the way the user expects: case-insensitively on Windows,
/// exactly on other platforms.
pub fn same_path(left: &Path, right: &Path) -> bool {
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

/// Formats a path with forward slashes (used when storing paths in JSON).
pub fn forward_slashes(path: &Path) -> String {
    let mut out = String::new();
    for component in path.components() {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(&component.as_os_str().to_string_lossy());
    }
    out
}

/// Lexically normalises `.` and `..` without touching the filesystem.
pub fn normalize_path(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        use std::path::Component;
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                // Pop a normal component if possible; otherwise keep the `..`
                // (for relative paths) but never climb above a root/prefix.
                let popped = out.pop();
                if !popped {
                    out.push("..");
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}
