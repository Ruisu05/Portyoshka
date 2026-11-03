//! IPC data contract. Every type here is serialized to the renderer with the
//! same shape as the `PortyoshkaApi` types in `src/shared/types.ts` (camelCase
//! field names, `null` where the TypeScript type says `| null`).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use crate::error::AppErrorInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Windows,
    Macos,
    Linux,
}

impl Platform {
    pub fn current() -> Self {
        if cfg!(target_os = "windows") {
            Platform::Windows
        } else if cfg!(target_os = "macos") {
            Platform::Macos
        } else {
            Platform::Linux
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RepoHost {
    Github,
    Gitlab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum RomHandling {
    #[default]
    NativeWizard,
    CopyToWorkingDir,
    CopyToExeDir,
    CliArg,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ValidHashes {
    pub sha1: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md5: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RomSpec {
    pub required: bool,
    pub accepted_extensions: Vec<String>,
    pub valid_hashes: ValidHashes,
    pub handling: RomHandling,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filename: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cli_arg: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ModSourceConfig {
    Index {
        index_url: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        fallback_index_url: Option<String>,
    },
    Gamebanana {
        game_id: u64,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ModLayout {
    FolderPerMod,
    FlatFiles,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortModsConfig {
    pub source: ModSourceConfig,
    pub layout: ModLayout,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_data_folder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub portable_marker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mod_file_extensions: Option<Vec<String>>,
}

/// `Partial<Record<Platform, string>>` from the TypeScript registry.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PlatformMap {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub macos: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub linux: Option<String>,
}

impl PlatformMap {
    pub fn get(&self, platform: Platform) -> Option<&String> {
        match platform {
            Platform::Windows => self.windows.as_ref(),
            Platform::Macos => self.macos.as_ref(),
            Platform::Linux => self.linux.as_ref(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortConfig {
    pub id: String,
    pub display_name: String,
    pub repo: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repo_host: Option<RepoHost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    pub asset_pattern: PlatformMap,
    pub executable: PlatformMap,
    pub rom: RomSpec,
    pub preserve_on_update: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preserve_on_update_relative_to_executable: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_output: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mods: Option<PortModsConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseAsset {
    pub name: String,
    pub browser_download_url: String,
    pub size: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub digest: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInfo {
    pub tag: String,
    pub name: String,
    pub published_at: String,
    pub assets: Vec<ReleaseAsset>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum InstallStage {
    Queued,
    CheckingRelease,
    Downloading,
    Extracting,
    Finalizing,
    Done,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallProgress {
    pub port_id: String,
    pub stage: InstallStage,
    pub percent: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl InstallProgress {
    pub fn new(port_id: impl Into<String>, stage: InstallStage) -> Self {
        Self {
            port_id: port_id.into(),
            stage,
            percent: 0.0,
            downloaded_bytes: 0,
            total_bytes: 0,
            message: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledPort {
    pub id: String,
    pub version: String,
    pub install_path: String,
    pub executable_path: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RomRecord {
    pub sha1: String,
    pub md5: String,
    pub source_path: String,
    pub cached_path: String,
    pub extension: String,
    pub size: u64,
    pub validated_at: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RomStatus {
    pub linked: bool,
    pub unverified: bool,
    pub rom: Option<RomRecord>,
}

impl RomStatus {
    pub fn empty() -> Self {
        Self {
            linked: false,
            unverified: false,
            rom: None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModZipInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModReleaseInfo {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zip: Option<ModZipInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModIndexEntry {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub categories: Option<Vec<String>>,
    /// The TypeScript field is `downloadURL` (capital URL), not `downloadUrl`.
    #[serde(rename = "downloadURL", skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latest: Option<ModReleaseInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModInfo {
    #[serde(flatten)]
    pub entry: ModIndexEntry,
    pub installed_version: Option<String>,
    pub installed_updated_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModCatalog {
    pub categories: Vec<String>,
    pub mods: Vec<ModInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryEntry {
    pub port: PortConfig,
    pub installed: Option<InstalledPort>,
    pub update_available: bool,
    pub latest_version: Option<String>,
    pub rom_status: RomStatus,
    pub running: bool,
    pub playtime_ms: i64,
    pub last_played_at: i64,
    pub in_steam: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheckResult {
    pub port_id: String,
    pub installed_version: Option<String>,
    pub latest_version: String,
    pub has_update: bool,
    pub error: Option<AppErrorInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelfUpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub has_update: bool,
    pub error: Option<AppErrorInfo>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCheckResponse {
    pub ports: Vec<UpdateCheckResult>,
    #[serde(rename = "self")]
    pub self_update: SelfUpdateInfo,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SelfUpdateStage {
    Downloading,
    Preparing,
    Opening,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelfUpdateProgress {
    pub stage: SelfUpdateStage,
    pub percent: f64,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsData {
    pub root_install_dir: String,
    pub github_token: String,
    pub port_dir_overrides: BTreeMap<String, String>,
    pub version: String,
}

/// Incoming `settings:set` patch.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsPatch {
    pub root_install_dir: Option<String>,
    pub github_token: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputStream {
    Stdout,
    Stderr,
}

/// Events pushed from Rust to the renderer over `portyoshka:event`.
#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub enum MainEvent {
    InstallProgress {
        progress: InstallProgress,
    },
    SelfUpdateProgress {
        progress: SelfUpdateProgress,
    },
    LaunchOutput {
        port_id: String,
        stream: OutputStream,
        data: String,
    },
    LaunchExit {
        port_id: String,
        code: Option<i32>,
        signal: Option<String>,
        failed: bool,
    },
    LaunchRestarted {
        port_id: String,
    },
}
