use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::db::Db;
use crate::models::{SettingsData, SettingsPatch};

const KEY_ROOT: &str = "rootInstallDir";
const KEY_TOKEN: &str = "githubToken";
const KEY_OVERRIDE_PREFIX: &str = "portDir:";

#[derive(Debug, Clone)]
pub struct SettingsStoreData {
    pub root_install_dir: String,
    pub github_token: String,
    pub port_dir_overrides: BTreeMap<String, String>,
}

pub fn get_settings(db: &Db, default_root: &Path) -> SettingsStoreData {
    SettingsStoreData {
        // Ignore blank values (which an old build could persist if Settings
        // was saved before it loaded); fall back to the default install dir.
        root_install_dir: db
            .get_setting(KEY_ROOT)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| default_root.to_string_lossy().into_owned()),
        github_token: db.get_setting(KEY_TOKEN).unwrap_or_default(),
        port_dir_overrides: list_overrides(db),
    }
}

pub fn to_settings_data(store: SettingsStoreData, version: &str) -> SettingsData {
    SettingsData {
        root_install_dir: store.root_install_dir,
        github_token: store.github_token,
        port_dir_overrides: store.port_dir_overrides,
        version: version.to_string(),
    }
}

pub fn list_overrides(db: &Db) -> BTreeMap<String, String> {
    let mut overrides = BTreeMap::new();
    for (key, value) in db.list_settings_by_prefix(KEY_OVERRIDE_PREFIX) {
        if value.is_empty() {
            continue;
        }
        let port_id = key[KEY_OVERRIDE_PREFIX.len()..].to_string();
        overrides.insert(port_id, value);
    }
    overrides
}

pub fn set_settings(db: &Db, default_root: &Path, patch: &SettingsPatch) -> SettingsStoreData {
    if let Some(root) = &patch.root_install_dir {
        db.set_setting(KEY_ROOT, root);
    }
    if let Some(token) = &patch.github_token {
        db.set_setting(KEY_TOKEN, token);
    }
    get_settings(db, default_root)
}

pub fn set_port_dir_override(
    db: &Db,
    default_root: &Path,
    port_id: &str,
    dir: Option<&str>,
) -> SettingsStoreData {
    let key = format!("{KEY_OVERRIDE_PREFIX}{port_id}");
    match dir {
        Some(dir) if !dir.is_empty() => db.set_setting(&key, dir),
        _ => db.set_setting(&key, ""),
    }
    get_settings(db, default_root)
}

pub fn get_root_install_dir(db: &Db, default_root: &Path) -> PathBuf {
    let root = match db.get_setting(KEY_ROOT) {
        Some(value) if !value.trim().is_empty() => PathBuf::from(value),
        _ => default_root.to_path_buf(),
    };
    // Settings are free text; resolve relative paths against the working
    // directory like Node's `path.resolve` did, so the DB never stores a
    // CWD-dependent install path.
    crate::paths::absolute_path(&root)
}

pub fn get_github_token(db: &Db) -> Option<String> {
    db.get_setting(KEY_TOKEN).filter(|token| !token.is_empty())
}

pub fn get_port_dir_override(db: &Db, port_id: &str) -> Option<String> {
    db.get_setting(&format!("{KEY_OVERRIDE_PREFIX}{port_id}"))
        .filter(|value| !value.is_empty())
}
