use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tauri::{AppHandle, Emitter};

use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::install_queue::InstallQueue;
use crate::models::{MainEvent, Platform, SettingsData, UpdateCheckResult};
use crate::paths::{self, AppPaths};
use crate::services::launcher::LaunchManager;
use crate::services::settings;

/// Everything an IPC command or background task may need. Managed by Tauri as
/// `Arc<AppState>` so long-running tasks (installs, launched games) can hold on
/// to it after the command returns.
pub struct AppState {
    pub app: AppHandle,
    pub platform: Platform,
    pub paths: AppPaths,
    pub home_dir: PathBuf,
    pub default_root_install_dir: PathBuf,
    pub db: Arc<Db>,
    pub http: reqwest::Client,
    pub launch: Arc<LaunchManager>,
    pub install: Arc<InstallQueue>,
    pub update_results: Mutex<Vec<UpdateCheckResult>>,
}

impl AppState {
    pub fn init(app: &AppHandle) -> AppResult<Self> {
        let home_dir = paths::home_dir();
        let default_root_install_dir = paths::default_install_dir(&home_dir);
        let app_paths = AppPaths::new(paths::user_data_dir())?;
        let db = Arc::new(Db::open(&app_paths.db_file)?);
        let platform = Platform::current();
        let http = reqwest::Client::builder()
            .user_agent("portyoshka")
            .timeout(Duration::from_secs(120))
            // A stalled connection must not leave downloads/API calls waiting
            // for the whole request timeout (mod downloads, for example, have
            // no user-visible cancel path).
            .read_timeout(Duration::from_secs(60))
            .build()
            .map_err(|err| {
                AppError::unknown("Could not create the HTTP client").with_detail(err.to_string())
            })?;
        let launch = Arc::new(LaunchManager::new(app.clone(), Arc::clone(&db), platform));

        Ok(Self {
            app: app.clone(),
            platform,
            paths: app_paths,
            home_dir,
            default_root_install_dir,
            db,
            http,
            launch,
            install: Arc::new(InstallQueue::new()),
            update_results: Mutex::new(Vec::new()),
        })
    }

    pub fn emit(&self, event: MainEvent) {
        let _ = self.app.emit("portyoshka:event", event);
    }

    pub fn settings_data(&self) -> SettingsData {
        let store = settings::get_settings(&self.db, &self.default_root_install_dir);
        settings::to_settings_data(store, env!("CARGO_PKG_VERSION"))
    }

    pub fn root_install_dir(&self) -> PathBuf {
        settings::get_root_install_dir(&self.db, &self.default_root_install_dir)
    }

    pub fn github_token(&self) -> Option<String> {
        settings::get_github_token(&self.db)
    }

    pub fn port_dir_override(&self, port_id: &str) -> Option<String> {
        settings::get_port_dir_override(&self.db, port_id)
    }

    /// Resolves where a port installs: the per-port override if set, otherwise
    /// `<rootInstallDir>/<portId>`. Relative overrides are resolved against the
    /// working directory (like the Electron build's `path.resolve`).
    pub fn install_dir_for(&self, port_id: &str) -> PathBuf {
        match self.port_dir_override(port_id) {
            Some(override_dir) => paths::absolute_path(&PathBuf::from(override_dir)),
            None => self.root_install_dir().join(port_id),
        }
    }

    /// `%~dp0`-style base directory for the running executable (used by the
    /// self-updater on Linux/macOS).
    pub fn current_exe(&self) -> AppResult<PathBuf> {
        std::env::current_exe().map_err(|err| {
            AppError::unknown("Could not locate the running executable")
                .with_detail(err.to_string())
        })
    }
}
