//! Mod catalogs and installation.
//!
//! Two catalog sources are supported, mirroring `src/main/services/mods.ts`:
//!
//! * `GameBanana` — the apiv11 "Subfeed" endpoint of a game, paged until the
//!   API reports the feed is complete. Installing a mod downloads one of the
//!   archives attached to it and copies the mod files next to the game
//!   executable (the "flat files" layout used by the Ship of Harkinian ports).
//! * a static JSON index (`schema_version: 1`) with one release per mod. These
//!   mods are installed into their own folder (`<modsDir>/<modId>/`) and carry
//!   a `manifest.json` at the zip root.
//!
//! Catalog responses are cached in memory for ten minutes, like the Electron
//! implementation.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use crate::db::now_ms;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::models::{
    InstalledPort, ModCatalog, ModIndexEntry, ModInfo, ModLayout, ModReleaseInfo, ModSourceConfig,
    ModZipInfo, Platform, PortConfig, PortModsConfig,
};
use crate::paths;
use crate::services::downloader::{self, DownloadOptions};
use crate::services::extractor::{self, ArchiveKind, ZipEntryInfo};
use crate::state::AppState;

const FETCH_TIMEOUT: Duration = Duration::from_secs(30);
const CATALOG_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const MAX_GAMEBANANA_PAGES: u32 = 60;
const USER_AGENT: &str = "portyoshka";
const GAMEBANANA_CSV_PROPERTIES: &str = "_idRow,_sName,_sModelName,_sVersion,_tsDateUpdated,\
_tsDateModified,_bHasFiles,_bIsObsolete,_aSubmitter,_aPreviewMedia,_aRootCategory";

// ---------------------------------------------------------------------------
// Catalog cache
// ---------------------------------------------------------------------------

struct CatalogCacheEntry {
    fetched_at: Instant,
    categories: Vec<String>,
    entries: Vec<ModIndexEntry>,
}

fn catalog_cache() -> &'static Mutex<HashMap<String, CatalogCacheEntry>> {
    static CACHE: OnceLock<Mutex<HashMap<String, CatalogCacheEntry>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

// ---------------------------------------------------------------------------
// Small JSON helpers (the Electron code leans on duck typing)
// ---------------------------------------------------------------------------

fn json_str(value: &Json) -> Option<String> {
    value
        .as_str()
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

fn json_timestamp(value: &Json) -> Option<i64> {
    if let Some(number) = value.as_i64() {
        return Some(number);
    }
    if let Some(number) = value.as_u64() {
        return i64::try_from(number).ok();
    }
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .map(|number| number as i64)
}

fn json_size(value: &Json) -> Option<u64> {
    if let Some(number) = value.as_u64() {
        return Some(number);
    }
    if let Some(number) = value.as_i64() {
        return u64::try_from(number).ok();
    }
    value
        .as_f64()
        .filter(|number| number.is_finite() && *number >= 0.0)
        .map(|number| number as u64)
}

/// GameBanana ids are JSON numbers; the TypeScript code stringifies them.
fn json_id(value: &Json) -> Option<String> {
    if let Some(number) = value.as_u64() {
        return Some(number.to_string());
    }
    if let Some(number) = value.as_i64() {
        return Some(number.to_string());
    }
    value
        .as_f64()
        .filter(|number| number.is_finite())
        .map(|number| format!("{number}"))
}

// ---------------------------------------------------------------------------
// HTTP
// ---------------------------------------------------------------------------

fn network_error() -> AppError {
    AppError::new(
        ErrorCode::NetworkOffline,
        "Cannot reach the mod source. Check your network connection.",
    )
}

fn download_error() -> AppError {
    AppError::new(
        ErrorCode::NetworkOffline,
        "Cannot download the mod. Check your network connection.",
    )
}

/// Maps only transport-level download failures to the mod-specific "no
/// network" message. HTTP failures keep `DOWNLOAD_FAILED` (with the status in
/// the detail), matching the Electron build.
fn map_mod_download_error(error: AppError) -> AppError {
    if error.code() == ErrorCode::NetworkOffline {
        download_error()
    } else {
        error
    }
}

async fn fetch_text(state: &AppState, url: &str) -> AppResult<String> {
    let response = state
        .http
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .header(reqwest::header::USER_AGENT, USER_AGENT)
        .timeout(FETCH_TIMEOUT)
        .send()
        .await
        .map_err(|err| {
            let detail = err.to_string();
            let error = network_error();
            if detail.is_empty() {
                error
            } else {
                error.with_detail(detail)
            }
        })?;
    if !response.status().is_success() {
        return Err(AppError::new(
            ErrorCode::ApiError,
            format!(
                "The mod source returned HTTP {}",
                response.status().as_u16()
            ),
        ));
    }
    response.text().await.map_err(|_| network_error())
}

async fn fetch_json(state: &AppState, url: &str) -> AppResult<Json> {
    let text = fetch_text(state, url).await?;
    serde_json::from_str(&text)
        .map_err(|_| AppError::new(ErrorCode::ApiError, "The mod source returned invalid JSON"))
}

fn sort_entries(entries: &mut [ModIndexEntry]) {
    // localeCompare-ish: case-insensitive primary key, stable fallback.
    entries.sort_by(|a, b| {
        a.title
            .to_lowercase()
            .cmp(&b.title.to_lowercase())
            .then_with(|| a.title.cmp(&b.title))
    });
}

// ---------------------------------------------------------------------------
// JSON index catalogs
// ---------------------------------------------------------------------------

fn strip_github_prefix(value: &str) -> &str {
    value
        .strip_prefix("https://github.com/")
        .or_else(|| value.strip_prefix("http://github.com/"))
        .unwrap_or(value)
}

fn parse_index_entries(document: &Json) -> (Vec<String>, Vec<ModIndexEntry>) {
    let categories = document
        .get("categories")
        .and_then(Json::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();

    let mut entries = Vec::new();
    if let Some(mods) = document.get("mods").and_then(Json::as_array) {
        for raw in mods {
            let Some(id) = raw
                .get("id")
                .and_then(Json::as_str)
                .filter(|id| !id.is_empty())
            else {
                continue;
            };
            let latest = raw
                .get("latest")
                .filter(|value| value.is_object())
                .map(|latest| ModReleaseInfo {
                    version: latest.get("version").and_then(json_str),
                    tag: latest.get("tag").and_then(json_str),
                    zip: latest
                        .get("zip")
                        .filter(|value| value.is_object())
                        .map(|zip| ModZipInfo {
                            name: zip.get("name").and_then(json_str),
                            url: zip.get("url").and_then(json_str),
                            size: zip.get("size").and_then(json_size),
                        }),
                });
            let page_url = match raw.get("github").and_then(json_str) {
                Some(github) => Some(format!(
                    "https://github.com/{}",
                    strip_github_prefix(&github)
                )),
                None => raw.get("repo").and_then(json_str),
            };
            let entry_categories = raw.get("categories").and_then(Json::as_array).map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_owned))
                    .collect::<Vec<_>>()
            });
            entries.push(ModIndexEntry {
                id: id.to_owned(),
                title: raw
                    .get("title")
                    .and_then(json_str)
                    .unwrap_or_else(|| id.to_owned()),
                author: raw.get("author").and_then(json_str),
                version: raw.get("version").and_then(json_str),
                summary: raw.get("summary").and_then(json_str),
                categories: entry_categories,
                download_url: raw.get("downloadURL").and_then(json_str),
                latest,
                thumbnail: raw.get("thumbnail").and_then(json_str),
                updated_at: None,
                page_url,
            });
        }
    }
    sort_entries(&mut entries);
    (categories, entries)
}

async fn fetch_index_catalog(
    state: &AppState,
    index_url: &str,
    fallback_index_url: Option<&str>,
) -> AppResult<(Vec<String>, Vec<ModIndexEntry>)> {
    let text = match fetch_text(state, index_url).await {
        Ok(text) => text,
        Err(error) => match fallback_index_url {
            Some(fallback) => fetch_text(state, fallback).await?,
            None => return Err(error),
        },
    };
    let document: Json = serde_json::from_str(&text)
        .map_err(|_| AppError::new(ErrorCode::ApiError, "The mod index is not valid JSON"))?;
    let schema = document.get("schema_version");
    let supported = schema
        .and_then(Json::as_f64)
        .map(|version| version == 1.0)
        .unwrap_or(false);
    if !supported {
        let shown = schema
            .map(|value| value.to_string())
            .unwrap_or_else(|| "undefined".to_owned());
        return Err(AppError::new(
            ErrorCode::ApiError,
            format!("Unsupported mod index schema: {shown}"),
        ));
    }
    Ok(parse_index_entries(&document))
}

// ---------------------------------------------------------------------------
// GameBanana catalogs
// ---------------------------------------------------------------------------

fn gamebanana_thumbnail(raw: &Json) -> Option<String> {
    let first = raw
        .get("_aPreviewMedia")?
        .get("_aImages")?
        .as_array()?
        .first()?;
    let base = first.get("_sBaseUrl").and_then(json_str);
    let file = first
        .get("_sFile220")
        .and_then(json_str)
        .or_else(|| first.get("_sFile100").and_then(json_str))
        .or_else(|| first.get("_sFile").and_then(json_str));
    match (base, file) {
        (Some(base), Some(file)) => Some(format!("{base}/{file}")),
        _ => None,
    }
}

fn parse_gamebanana_record(raw: &Json) -> Option<ModIndexEntry> {
    if raw.get("_sModelName").and_then(Json::as_str) != Some("Mod") {
        return None;
    }
    if raw.get("_bHasFiles").and_then(Json::as_bool) != Some(true) {
        return None;
    }
    if raw.get("_bIsObsolete").and_then(Json::as_bool) == Some(true) {
        return None;
    }
    let id = raw.get("_idRow").and_then(json_id)?;
    let category = raw
        .get("_aRootCategory")
        .and_then(|category| category.get("_sName"))
        .and_then(json_str);
    let updated_at = raw
        .get("_tsDateUpdated")
        .and_then(json_timestamp)
        .or_else(|| raw.get("_tsDateModified").and_then(json_timestamp));
    Some(ModIndexEntry {
        id: id.clone(),
        title: raw
            .get("_sName")
            .and_then(json_str)
            .unwrap_or_else(|| id.clone()),
        author: raw
            .get("_aSubmitter")
            .and_then(|submitter| submitter.get("_sName"))
            .and_then(json_str),
        version: raw.get("_sVersion").and_then(json_str),
        summary: None,
        categories: category.map(|category| vec![category]),
        download_url: None,
        latest: None,
        thumbnail: gamebanana_thumbnail(raw),
        updated_at,
        page_url: Some(format!("https://gamebanana.com/mods/{id}")),
    })
}

async fn fetch_gamebanana_catalog(
    state: &AppState,
    game_id: u64,
) -> AppResult<(Vec<String>, Vec<ModIndexEntry>)> {
    let mut entries = Vec::new();
    for page in 1..=MAX_GAMEBANANA_PAGES {
        let url = format!(
            "https://gamebanana.com/apiv11/Game/{game_id}/Subfeed?_nPage={page}&_csvProperties={GAMEBANANA_CSV_PROPERTIES}"
        );
        let document = fetch_json(state, &url).await?;
        let records = document.get("_aRecords").and_then(Json::as_array);
        let empty = records.map(|records| records.is_empty()).unwrap_or(true);
        if let Some(records) = records {
            for raw in records {
                if let Some(entry) = parse_gamebanana_record(raw) {
                    entries.push(entry);
                }
            }
        }
        let complete = document
            .get("_aMetadata")
            .and_then(|metadata| metadata.get("_bIsComplete"))
            .and_then(Json::as_bool)
            == Some(true);
        if empty || complete {
            break;
        }
    }
    sort_entries(&mut entries);
    Ok((Vec::new(), entries))
}

async fn fetch_catalog(
    state: &AppState,
    config: &PortModsConfig,
) -> AppResult<(Vec<String>, Vec<ModIndexEntry>)> {
    let cache_key = match &config.source {
        ModSourceConfig::Index { index_url, .. } => index_url.clone(),
        ModSourceConfig::Gamebanana { game_id } => format!("gamebanana:{game_id}"),
    };
    {
        let cache = catalog_cache()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(cached) = cache.get(&cache_key) {
            if cached.fetched_at.elapsed() < CATALOG_CACHE_TTL {
                return Ok((cached.categories.clone(), cached.entries.clone()));
            }
        }
    }

    let result = match &config.source {
        ModSourceConfig::Gamebanana { game_id } => {
            fetch_gamebanana_catalog(state, *game_id).await?
        }
        ModSourceConfig::Index {
            index_url,
            fallback_index_url,
        } => fetch_index_catalog(state, index_url, fallback_index_url.as_deref()).await?,
    };

    let mut cache = catalog_cache()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache.insert(
        cache_key,
        CatalogCacheEntry {
            fetched_at: Instant::now(),
            categories: result.0.clone(),
            entries: result.1.clone(),
        },
    );
    Ok(result)
}

// ---------------------------------------------------------------------------
// Mods directory
// ---------------------------------------------------------------------------

/// Where this port's mods live: next to the executable for flat-file layouts
/// (and portable installs), otherwise the platform app-data directory.
pub fn resolve_mods_dir(
    platform: Platform,
    installed: &InstalledPort,
    config: &PortModsConfig,
) -> PathBuf {
    let executable = Path::new(&installed.executable_path);
    let exe_dir = executable
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));

    if config.layout == ModLayout::FlatFiles {
        return exe_dir.join("mods");
    }
    if let Some(marker) = config.portable_marker.as_deref() {
        if exe_dir.join(marker).exists() {
            return exe_dir.join("mods");
        }
    }

    if platform == Platform::Windows {
        // `%APPDATA%/<appDataFolder>/mods`; without an appDataFolder the
        // Electron build fell through to the XDG layout, so keep that fallback
        // for migration compatibility.
        if let Some(appdata) = std::env::var_os("APPDATA").filter(|value| !value.is_empty()) {
            if let Some(folder) = config
                .app_data_folder
                .as_deref()
                .filter(|value| !value.is_empty())
            {
                return PathBuf::from(appdata).join(folder).join("mods");
            }
        }
    }
    if platform == Platform::Macos {
        let mut dir = paths::home_dir()
            .join("Library")
            .join("Application Support");
        if let Some(folder) = config.app_data_folder.as_deref() {
            dir.push(folder);
        }
        return dir.join("mods");
    }

    let data_home = std::env::var_os("XDG_DATA_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| paths::home_dir().join(".local").join("share"));
    let mut dir = data_home;
    if let Some(folder) = config.app_data_folder.as_deref() {
        dir.push(folder);
    }
    dir.join("mods")
}

// ---------------------------------------------------------------------------
// Flat-files registry (`<dataDir>/mods-registry/<portId>.json`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct InstalledModRecord {
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    updated_at: Option<i64>,
    #[serde(default)]
    files: Vec<String>,
}

type ModRegistry = BTreeMap<String, InstalledModRecord>;

fn registry_path(data_dir: &Path, port_id: &str) -> PathBuf {
    data_dir
        .join("mods-registry")
        .join(format!("{port_id}.json"))
}

fn read_registry(data_dir: &Path, port_id: &str) -> ModRegistry {
    let path = registry_path(data_dir, port_id);
    if !path.exists() {
        return ModRegistry::new();
    }
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|text| serde_json::from_str::<ModRegistry>(&text).ok())
        .unwrap_or_default()
}

fn write_registry(data_dir: &Path, port_id: &str, registry: &ModRegistry) -> AppResult<()> {
    let path = registry_path(data_dir, port_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| AppError::io("Could not create the mods registry folder", err))?;
    }
    let text = serde_json::to_string_pretty(registry).map_err(|err| {
        AppError::unknown("Could not encode the mods registry").with_detail(err.to_string())
    })?;
    std::fs::write(&path, text).map_err(|err| AppError::io("Could not save the mods registry", err))
}

fn record_installed_flat_mod(
    state: &AppState,
    port_id: &str,
    mod_id: &str,
    version: Option<String>,
    updated_at: Option<i64>,
    files: Vec<String>,
) -> AppResult<()> {
    let mut registry = read_registry(&state.paths.data_dir, port_id);
    registry.insert(
        mod_id.to_owned(),
        InstalledModRecord {
            version,
            updated_at,
            files,
        },
    );
    write_registry(&state.paths.data_dir, port_id, &registry)
}

fn read_manifest_version(mods_dir: &Path, mod_id: &str) -> Option<String> {
    // Go through the same traversal guard as install/uninstall: catalog ids are
    // remote data and must not be able to point the manifest read outside the
    // mods directory.
    let manifest_path = mod_folder(mods_dir, mod_id).ok()?.join("manifest.json");
    let text = std::fs::read_to_string(manifest_path).ok()?;
    let manifest: Json = serde_json::from_str(&text).ok()?;
    manifest
        .get("version")
        .and_then(Json::as_str)
        .map(str::to_owned)
}

fn prune_empty_dirs(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
            prune_empty_dirs(&path);
            // Fails when the directory is not empty; that is expected.
            let _ = std::fs::remove_dir(&path);
        }
    }
}

fn remove_file_ignore_missing(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

// ---------------------------------------------------------------------------
// Catalog assembly
// ---------------------------------------------------------------------------

/// The public catalog listing with install state merged in.
pub async fn get_mods(
    state: &AppState,
    port: &PortConfig,
    installed: &InstalledPort,
) -> AppResult<ModCatalog> {
    let config = port
        .mods
        .as_ref()
        .ok_or_else(|| AppError::unknown("This port has no mod support"))?;
    let (categories, entries) = fetch_catalog(state, config).await?;
    let mods_dir = resolve_mods_dir(state.platform, installed, config);
    let registry = if config.layout == ModLayout::FlatFiles {
        Some(read_registry(&state.paths.data_dir, &port.id))
    } else {
        None
    };

    let mods = entries
        .into_iter()
        .map(|entry| {
            let (installed_version, installed_updated_at) = match &registry {
                Some(registry) => {
                    let record = registry.get(&entry.id);
                    (
                        record.and_then(|record| record.version.clone()),
                        record.and_then(|record| record.updated_at),
                    )
                }
                None => (read_manifest_version(&mods_dir, &entry.id), None),
            };
            ModInfo {
                entry,
                installed_version,
                installed_updated_at,
            }
        })
        .collect();
    Ok(ModCatalog { categories, mods })
}

// ---------------------------------------------------------------------------
// Zip helpers
// ---------------------------------------------------------------------------

fn normalize_entry_name(name: &str) -> String {
    name.replace('\\', "/")
}

fn common_prefix_from_names(files: &[String]) -> String {
    if files.iter().any(|name| name == "manifest.json") {
        return String::new();
    }
    let mut top_folders: HashSet<&str> = HashSet::new();
    for name in files {
        if let Some(folder) = normalized_first_component(name) {
            top_folders.insert(folder);
        }
    }
    if top_folders.len() == 1 {
        let folder = *top_folders.iter().next().unwrap_or(&"");
        let prefix = format!("{folder}/");
        if files.iter().all(|name| name.starts_with(&prefix)) {
            return prefix;
        }
    }
    String::new()
}

fn normalized_first_component(name: &str) -> Option<&str> {
    name.split('/').next()
}

fn common_prefix(entries: &[ZipEntryInfo]) -> String {
    let files: Vec<String> = entries
        .iter()
        .filter(|entry| !entry.directory)
        .map(|entry| normalize_entry_name(&entry.name))
        .collect();
    common_prefix_from_names(&files)
}

fn matches_mod_file(name: &str, extensions: &[String]) -> bool {
    let lower = name.to_lowercase();
    extensions
        .iter()
        .any(|extension| lower.ends_with(&extension.to_lowercase()))
}

fn extensions_label(extensions: &[String]) -> String {
    if extensions.is_empty() {
        "none configured".to_owned()
    } else {
        extensions.join(", ")
    }
}

async fn read_zip_entries(archive: &Path) -> AppResult<Vec<ZipEntryInfo>> {
    let archive = archive.to_path_buf();
    tokio::task::spawn_blocking(move || extractor::read_zip_entries(&archive))
        .await
        .map_err(|err| {
            AppError::unknown("Could not read the mod zip").with_detail(err.to_string())
        })?
}

fn reject_baseroms(entries: &[ZipEntryInfo]) -> AppResult<()> {
    if entries
        .iter()
        .any(|entry| !entry.directory && normalize_entry_name(&entry.name).contains("baseroms/"))
    {
        return Err(AppError::new(
            ErrorCode::ExtractFailed,
            "Mod archives must not include user-supplied baseroms files",
        ));
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Downloads
// ---------------------------------------------------------------------------

async fn download_mod_archive(state: &AppState, url: &str, dest: &Path) -> AppResult<()> {
    downloader::download_to_file(
        &state.http,
        url,
        dest,
        DownloadOptions {
            expected_size: None,
            digest_sha256: None,
            on_progress: None,
            cancel: None,
        },
    )
    .await
}

fn temp_archive_path(state: &AppState, port_id: &str, mod_id: &str, suffix: &str) -> PathBuf {
    state
        .paths
        .tmp_dir
        .join(format!("{port_id}-mod-{mod_id}-{}{suffix}", now_ms()))
}

fn remove_file_quietly(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn remove_dir_quietly(path: &Path) {
    let _ = std::fs::remove_dir_all(path);
}

// ---------------------------------------------------------------------------
// Install: JSON index (folder-per-mod)
// ---------------------------------------------------------------------------

fn index_zip_url(entry: &ModIndexEntry) -> Option<String> {
    entry
        .latest
        .as_ref()
        .and_then(|latest| latest.zip.as_ref())
        .and_then(|zip| zip.url.clone())
        .or_else(|| entry.download_url.clone())
}

/// Resolves `<modsDir>/<modId>` for a folder-per-mod install, rejecting ids
/// that would escape the mods folder.
fn mod_folder(mods_dir: &Path, mod_id: &str) -> AppResult<PathBuf> {
    let path = mods_dir.join(mod_id);
    let escaping = mod_id.is_empty()
        || mod_id == "."
        || mod_id == ".."
        || mod_id.contains(['/', '\\', ':'])
        || path.parent() != Some(mods_dir);
    if escaping {
        return Err(AppError::unknown(format!("Invalid mod id: {mod_id}")));
    }
    Ok(path)
}

async fn install_from_index(
    state: &AppState,
    port: &PortConfig,
    installed: &InstalledPort,
    config: &PortModsConfig,
    entry: &ModIndexEntry,
) -> AppResult<()> {
    let url = index_zip_url(entry).ok_or_else(|| {
        AppError::new(
            ErrorCode::NoAsset,
            "This mod has no installable release or download",
        )
    })?;
    let archive_path = temp_archive_path(state, &port.id, &entry.id, ".zip");

    let result: AppResult<()> = async {
        download_mod_archive(state, &url, &archive_path)
            .await
            .map_err(map_mod_download_error)?;
        let entries = read_zip_entries(&archive_path).await?;
        reject_baseroms(&entries)?;
        let prefix = common_prefix(&entries);
        let manifest_name = format!("{prefix}manifest.json");
        if !entries
            .iter()
            .any(|entry| !entry.directory && normalize_entry_name(&entry.name) == manifest_name)
        {
            return Err(AppError::new(
                ErrorCode::ExtractFailed,
                "The mod zip has no readable manifest.json",
            ));
        }

        let mods_dir = resolve_mods_dir(state.platform, installed, config);
        let dest_dir = mod_folder(&mods_dir, &entry.id)?;
        if dest_dir.exists() {
            std::fs::remove_dir_all(&dest_dir)
                .map_err(|err| AppError::io("Could not clear the old mod folder", err))?;
        }
        std::fs::create_dir_all(&dest_dir)
            .map_err(|err| AppError::io("Could not create the mod folder", err))?;

        let names: HashSet<String> = entries
            .iter()
            .filter(|entry| !entry.directory)
            .map(|entry| entry.name.clone())
            .collect();
        extractor::extract_selected_zip(&archive_path, &dest_dir, &prefix, &names).await
    }
    .await;

    remove_file_quietly(&archive_path);
    result
}

// ---------------------------------------------------------------------------
// Install: GameBanana (flat files)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
struct GamebananaFile {
    name: String,
    url: String,
    version: Option<String>,
    added_at: i64,
}

async fn fetch_gamebanana_files(state: &AppState, mod_id: &str) -> AppResult<Vec<GamebananaFile>> {
    let document = fetch_json(
        state,
        &format!("https://gamebanana.com/apiv11/Mod/{mod_id}?_csvProperties=_aFiles"),
    )
    .await?;
    let mut files = Vec::new();
    if let Some(raw_files) = document.get("_aFiles").and_then(Json::as_array) {
        for raw in raw_files {
            let Some(url) = raw.get("_sDownloadUrl").and_then(json_str) else {
                continue;
            };
            let Some(name) = raw.get("_sFile").and_then(json_str) else {
                continue;
            };
            files.push(GamebananaFile {
                name,
                url,
                version: raw.get("_sVersion").and_then(json_str),
                added_at: raw
                    .get("_tsDateAdded")
                    .and_then(json_timestamp)
                    .unwrap_or(0),
            });
        }
    }
    Ok(files)
}

fn pick_gamebanana_file(files: &[GamebananaFile]) -> Option<&GamebananaFile> {
    files
        .iter()
        .find(|file| file.name.to_lowercase().ends_with(".zip"))
        .or_else(|| {
            files.iter().find(|file| {
                let lower = file.name.to_lowercase();
                lower.ends_with(".tar.gz") || lower.ends_with(".tgz")
            })
        })
}

/// Detects the archive type from the file content, falling back to the name.
fn detect_mod_archive_kind(path: &Path, file_name: &str) -> ArchiveKind {
    match extractor::detect_archive_kind_by_content(path) {
        ArchiveKind::Unsupported => extractor::detect_archive_kind(file_name),
        kind => kind,
    }
}

fn archive_suffix(file_name: &str) -> &'static str {
    let lower = file_name.to_lowercase();
    if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        ".tar.gz"
    } else {
        ".zip"
    }
}

#[allow(clippy::too_many_arguments)]
async fn install_flat_zip(
    state: &AppState,
    port: &PortConfig,
    installed: &InstalledPort,
    config: &PortModsConfig,
    entry: &ModIndexEntry,
    file: &GamebananaFile,
    archive_path: &Path,
    extensions: &[String],
) -> AppResult<()> {
    let entries = read_zip_entries(archive_path).await?;
    reject_baseroms(&entries)?;
    let prefix = common_prefix(&entries);
    let candidates: Vec<&ZipEntryInfo> = entries
        .iter()
        .filter(|zip_entry| {
            !zip_entry.directory
                && normalize_entry_name(&zip_entry.name).starts_with(&prefix)
                && matches_mod_file(&zip_entry.name, extensions)
        })
        .collect();
    if candidates.is_empty() {
        return Err(AppError::new(
            ErrorCode::ExtractFailed,
            format!(
                "The archive has no mod files ({})",
                extensions_label(extensions)
            ),
        ));
    }

    let mods_dir = resolve_mods_dir(state.platform, installed, config);
    std::fs::create_dir_all(&mods_dir)
        .map_err(|err| AppError::io("Could not create the mods folder", err))?;

    let rel_files: Vec<String> = candidates
        .iter()
        .map(|zip_entry| {
            let name = normalize_entry_name(&zip_entry.name);
            name[prefix.len()..].to_owned()
        })
        .collect();
    for relative in &rel_files {
        // Validate before touching disk: stale-file removal must never be able
        // to delete something outside the mods folder (zip-slip guard).
        let target = paths::safe_join(&mods_dir, relative)?;
        remove_file_ignore_missing(&target)
            .map_err(|err| AppError::io("Could not replace the existing mod file", err))?;
    }

    let names: HashSet<String> = candidates
        .iter()
        .map(|zip_entry| zip_entry.name.clone())
        .collect();
    extractor::extract_selected_zip(archive_path, &mods_dir, &prefix, &names).await?;

    record_installed_flat_mod(
        state,
        &port.id,
        &entry.id,
        entry.version.clone().or_else(|| file.version.clone()),
        Some(entry.updated_at.unwrap_or(file.added_at)),
        rel_files,
    )
}

/// Collects every regular file below `root` as `(absolute_path, relative_path)`
/// with forward slashes in the relative path.
fn collect_staging_files(root: &Path) -> std::io::Result<Vec<(PathBuf, String)>> {
    let mut files = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let file_type = entry.file_type()?;
            if file_type.is_dir() {
                stack.push(path);
            } else if file_type.is_file() {
                let relative = path
                    .strip_prefix(root)
                    .map(|relative| {
                        relative
                            .components()
                            .map(|component| component.as_os_str().to_string_lossy())
                            .collect::<Vec<_>>()
                            .join("/")
                    })
                    .unwrap_or_default();
                if !relative.is_empty() {
                    files.push((path, relative));
                }
            }
        }
    }
    files.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(files)
}

/// Copies the mod files out of an extracted archive into the flat-file mods
/// folder, mirroring the zip path (prefix stripping, stale file replacement).
fn materialize_flat_files(
    staging: &Path,
    mods_dir: &Path,
    extensions: &[String],
) -> AppResult<Vec<String>> {
    let entries = collect_staging_files(staging)
        .map_err(|err| AppError::io("Could not read the extracted mod archive", err))?;
    if entries
        .iter()
        .any(|(_, relative)| relative.contains("baseroms/"))
    {
        return Err(AppError::new(
            ErrorCode::ExtractFailed,
            "Mod archives must not include user-supplied baseroms files",
        ));
    }
    let names: Vec<String> = entries
        .iter()
        .map(|(_, relative)| relative.clone())
        .collect();
    let prefix = common_prefix_from_names(&names);
    let candidates: Vec<&(PathBuf, String)> = entries
        .iter()
        .filter(|(_, relative)| {
            relative.starts_with(&prefix) && matches_mod_file(relative, extensions)
        })
        .collect();
    if candidates.is_empty() {
        return Err(AppError::new(
            ErrorCode::ExtractFailed,
            format!(
                "The archive has no mod files ({})",
                extensions_label(extensions)
            ),
        ));
    }

    std::fs::create_dir_all(mods_dir)
        .map_err(|err| AppError::io("Could not create the mods folder", err))?;
    let mut rel_files = Vec::new();
    for (source, relative) in candidates {
        let relative = relative[prefix.len()..].to_owned();
        let target = mods_dir.join(&relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| AppError::io("Could not create a mod subfolder", err))?;
        }
        remove_file_ignore_missing(&target)
            .map_err(|err| AppError::io("Could not replace the existing mod file", err))?;
        std::fs::copy(source, &target)
            .map_err(|err| AppError::io("Could not copy a mod file into place", err))?;
        rel_files.push(relative);
    }
    Ok(rel_files)
}

#[allow(clippy::too_many_arguments)]
async fn install_flat_tar(
    state: &AppState,
    port: &PortConfig,
    installed: &InstalledPort,
    config: &PortModsConfig,
    entry: &ModIndexEntry,
    file: &GamebananaFile,
    archive_path: &Path,
    extensions: &[String],
) -> AppResult<()> {
    let staging = temp_archive_path(state, &port.id, &entry.id, "-staging");
    remove_dir_quietly(&staging);
    // Use the tar extractor directly: the temp archive keeps the *downloaded
    // file name's* suffix, which may not be `.tar.gz` even though the content
    // sniffing above detected a gzip tarball.
    if let Err(error) = extractor::extract_tar_gz(archive_path, &staging, None).await {
        remove_dir_quietly(&staging);
        return Err(error);
    }

    let mods_dir = resolve_mods_dir(state.platform, installed, config);
    let staging_for_task = staging.clone();
    let extensions_owned = extensions.to_vec();
    let materialized = tokio::task::spawn_blocking(move || {
        materialize_flat_files(&staging_for_task, &mods_dir, &extensions_owned)
    })
    .await
    .map_err(|err| {
        AppError::unknown("Could not read the extracted mod archive").with_detail(err.to_string())
    });
    remove_dir_quietly(&staging);
    let rel_files = materialized??;

    record_installed_flat_mod(
        state,
        &port.id,
        &entry.id,
        entry.version.clone().or_else(|| file.version.clone()),
        Some(entry.updated_at.unwrap_or(file.added_at)),
        rel_files,
    )
}

async fn install_from_gamebanana(
    state: &AppState,
    port: &PortConfig,
    installed: &InstalledPort,
    config: &PortModsConfig,
    entry: &ModIndexEntry,
) -> AppResult<()> {
    let files = fetch_gamebanana_files(state, &entry.id).await?;
    let file = pick_gamebanana_file(&files).cloned().ok_or_else(|| {
        AppError::new(
            ErrorCode::NoAsset,
            "This mod has no installable zip archive",
        )
    })?;
    let extensions = config.mod_file_extensions.clone().unwrap_or_default();
    let archive_path = temp_archive_path(state, &port.id, &entry.id, archive_suffix(&file.name));

    let result: AppResult<()> = async {
        download_mod_archive(state, &file.url, &archive_path)
            .await
            .map_err(map_mod_download_error)?;
        match detect_mod_archive_kind(&archive_path, &file.name) {
            ArchiveKind::Zip => {
                install_flat_zip(
                    state,
                    port,
                    installed,
                    config,
                    entry,
                    &file,
                    &archive_path,
                    &extensions,
                )
                .await
            }
            ArchiveKind::TarGz => {
                install_flat_tar(
                    state,
                    port,
                    installed,
                    config,
                    entry,
                    &file,
                    &archive_path,
                    &extensions,
                )
                .await
            }
            ArchiveKind::Unsupported => Err(AppError::new(
                ErrorCode::ExtractUnsupported,
                "Unsupported mod archive format",
            )),
        }
    }
    .await;

    remove_file_quietly(&archive_path);
    result
}

// ---------------------------------------------------------------------------
// Public install / uninstall
// ---------------------------------------------------------------------------

pub async fn install_mod(
    state: &AppState,
    port: &PortConfig,
    installed: &InstalledPort,
    mod_id: &str,
) -> AppResult<ModCatalog> {
    let config = port
        .mods
        .as_ref()
        .ok_or_else(|| AppError::unknown("This port has no mod support"))?;
    let (_, entries) = fetch_catalog(state, config).await?;
    let entry = entries
        .into_iter()
        .find(|entry| entry.id == mod_id)
        .ok_or_else(|| AppError::unknown(format!("Unknown mod: {mod_id}")))?;

    match &config.source {
        ModSourceConfig::Gamebanana { .. } => {
            install_from_gamebanana(state, port, installed, config, &entry).await?
        }
        ModSourceConfig::Index { .. } => {
            install_from_index(state, port, installed, config, &entry).await?
        }
    }
    get_mods(state, port, installed).await
}

pub async fn uninstall_mod(
    state: &AppState,
    port: &PortConfig,
    installed: &InstalledPort,
    mod_id: &str,
) -> AppResult<ModCatalog> {
    let config = port
        .mods
        .as_ref()
        .ok_or_else(|| AppError::unknown("This port has no mod support"))?;
    let mods_dir = resolve_mods_dir(state.platform, installed, config);

    if config.layout == ModLayout::FlatFiles {
        let mut registry = read_registry(&state.paths.data_dir, &port.id);
        let record = registry
            .get(mod_id)
            .cloned()
            .ok_or_else(|| AppError::unknown(format!("Mod '{mod_id}' is not installed")))?;
        for relative in &record.files {
            // Skip entries that would point outside the mods folder.
            let Ok(target) = paths::safe_join(&mods_dir, relative) else {
                continue;
            };
            remove_file_ignore_missing(&target)
                .map_err(|err| AppError::io("Could not remove a mod file", err))?;
        }
        prune_empty_dirs(&mods_dir);
        registry.remove(mod_id);
        write_registry(&state.paths.data_dir, &port.id, &registry)?;
        return get_mods(state, port, installed).await;
    }

    let dest_dir = mod_folder(&mods_dir, mod_id)?;
    if !dest_dir.exists() {
        return Err(AppError::unknown(format!(
            "Mod '{mod_id}' is not installed"
        )));
    }
    std::fs::remove_dir_all(&dest_dir)
        .map_err(|err| AppError::io("Could not remove the mod folder", err))?;
    get_mods(state, port, installed).await
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let counter = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "portyoshka-mods-test-{}-{label}-{counter}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("temp dir");
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn installed(exe_path: &Path) -> InstalledPort {
        InstalledPort {
            id: "test".to_owned(),
            version: "1.0.0".to_owned(),
            install_path: exe_path
                .parent()
                .unwrap_or_else(|| Path::new("."))
                .to_string_lossy()
                .into_owned(),
            executable_path: exe_path.to_string_lossy().into_owned(),
            updated_at: 0,
        }
    }

    fn folder_per_mod_config() -> PortModsConfig {
        PortModsConfig {
            source: ModSourceConfig::Index {
                index_url: "https://example.invalid/index.json".to_owned(),
                fallback_index_url: None,
            },
            layout: ModLayout::FolderPerMod,
            app_data_folder: Some("pokemon-love2d".to_owned()),
            portable_marker: Some("portable.txt".to_owned()),
            mod_file_extensions: None,
        }
    }

    fn flat_files_config() -> PortModsConfig {
        PortModsConfig {
            source: ModSourceConfig::Gamebanana { game_id: 16121 },
            layout: ModLayout::FlatFiles,
            app_data_folder: None,
            portable_marker: None,
            mod_file_extensions: Some(vec![".otr".to_owned(), ".o2r".to_owned()]),
        }
    }

    #[test]
    fn resolves_flat_files_next_to_the_executable() {
        let temp = TempDir::new("flat");
        let exe = temp.path.join("install").join("game.exe");
        let dir = resolve_mods_dir(Platform::Linux, &installed(&exe), &flat_files_config());
        assert_eq!(dir, temp.path.join("install").join("mods"));
    }

    #[test]
    fn resolves_portable_installs_next_to_the_executable() {
        let temp = TempDir::new("portable");
        let install_dir = temp.path.join("install");
        std::fs::create_dir_all(&install_dir).expect("install dir");
        std::fs::write(install_dir.join("portable.txt"), b"portable").expect("marker");
        let exe = install_dir.join("game.exe");
        let dir = resolve_mods_dir(Platform::Linux, &installed(&exe), &folder_per_mod_config());
        assert_eq!(dir, install_dir.join("mods"));
    }

    #[test]
    fn resolves_macos_folder_per_mod_under_application_support() {
        let temp = TempDir::new("mac");
        let exe = temp.path.join("install").join("game.app").join("game");
        let dir = resolve_mods_dir(Platform::Macos, &installed(&exe), &folder_per_mod_config());
        assert!(dir.ends_with(
            Path::new("Library")
                .join("Application Support")
                .join("pokemon-love2d")
                .join("mods")
        ));
    }

    #[test]
    fn rejects_mod_ids_that_escape_the_mods_dir() {
        let mods_dir = Path::new("mods");
        assert_eq!(
            mod_folder(mods_dir, "my_mod").expect("valid id"),
            PathBuf::from("mods").join("my_mod")
        );
        assert!(mod_folder(mods_dir, "../evil").is_err());
        assert!(mod_folder(mods_dir, "a/b").is_err());
        assert!(mod_folder(mods_dir, "a\\b").is_err());
        assert!(mod_folder(mods_dir, "").is_err());
        assert!(mod_folder(mods_dir, "..").is_err());
    }

    #[test]
    fn picks_the_common_zip_prefix() {
        assert_eq!(common_prefix_from_names(&["manifest.json".to_owned()]), "");
        assert_eq!(
            common_prefix_from_names(&[
                "mod-name/manifest.json".to_owned(),
                "mod-name/data/file.txt".to_owned(),
            ]),
            "mod-name/"
        );
        assert_eq!(
            common_prefix_from_names(
                &["a/manifest.json".to_owned(), "b/manifest.json".to_owned(),]
            ),
            ""
        );
        assert_eq!(
            common_prefix_from_names(&["mod/manifest.json".to_owned(), "other.txt".to_owned(),]),
            ""
        );
    }

    #[test]
    fn matches_mod_file_extensions_case_insensitively() {
        let extensions = vec![".otr".to_owned(), ".o2r".to_owned()];
        assert!(matches_mod_file("custom/thing.OTR", &extensions));
        assert!(matches_mod_file("thing.o2r", &extensions));
        assert!(!matches_mod_file("thing.zip", &extensions));
    }

    #[test]
    fn parses_the_json_index() {
        let document: Json = serde_json::from_str(
            r#"{
                "schema_version": 1,
                "categories": ["GAMEPLAY", 42, "UI"],
                "mods": [
                    {
                        "id": "zeta_mod",
                        "title": "Zeta Mod",
                        "author": "Someone",
                        "version": "1.0.0",
                        "categories": ["GAMEPLAY"],
                        "downloadURL": "https://example.invalid/zeta.zip",
                        "thumbnail": "thumb.png",
                        "github": "https://github.com/foo/zeta",
                        "latest": {
                            "version": "1.2.0",
                            "tag": "v1.2.0",
                            "zip": {
                                "name": "zeta-1.2.0.zip",
                                "url": "https://example.invalid/zeta-1.2.0.zip",
                                "size": 1234
                            }
                        }
                    },
                    {
                        "id": "alpha_mod",
                        "title": "alpha mod",
                        "repo": "https://example.invalid/alpha"
                    },
                    { "title": "missing id" },
                    { "id": "" }
                ]
            }"#,
        )
        .expect("json");
        let (categories, entries) = parse_index_entries(&document);
        assert_eq!(categories, vec!["GAMEPLAY".to_owned(), "UI".to_owned()]);
        // Sorted case-insensitively: "alpha mod" before "Zeta Mod".
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].id, "alpha_mod");
        assert_eq!(
            entries[0].page_url.as_deref(),
            Some("https://example.invalid/alpha")
        );
        assert_eq!(entries[1].id, "zeta_mod");
        assert_eq!(
            entries[1].page_url.as_deref(),
            Some("https://github.com/foo/zeta")
        );
        assert_eq!(
            entries[1].download_url.as_deref(),
            Some("https://example.invalid/zeta.zip")
        );
        let latest = entries[1].latest.as_ref().expect("latest");
        assert_eq!(latest.version.as_deref(), Some("1.2.0"));
        let zip = latest.zip.as_ref().expect("zip");
        assert_eq!(zip.size, Some(1234));
        assert_eq!(
            index_zip_url(&entries[1]).as_deref(),
            Some("https://example.invalid/zeta-1.2.0.zip")
        );
        // Fallback: downloadURL when there is no latest.zip.
        assert_eq!(index_zip_url(&entries[0]), None);
    }

    fn gamebanana_record() -> Json {
        serde_json::from_str(
            r#"{
                "_idRow": 25172,
                "_sName": "My Mod",
                "_sModelName": "Mod",
                "_sVersion": "2.1.0",
                "_bHasFiles": true,
                "_bIsObsolete": false,
                "_tsDateUpdated": 1700000000,
                "_tsDateModified": 1600000000,
                "_aSubmitter": { "_sName": "Author" },
                "_aRootCategory": { "_sName": "Gameplay" },
                "_aPreviewMedia": {
                    "_aImages": [
                        {
                            "_sBaseUrl": "https://images.example.invalid/mods/25172",
                            "_sFile220": "screen.220.jpg",
                            "_sFile100": "screen.100.jpg"
                        }
                    ]
                }
            }"#,
        )
        .expect("json")
    }

    #[test]
    fn parses_a_gamebanana_record() {
        let entry = parse_gamebanana_record(&gamebanana_record()).expect("entry");
        assert_eq!(entry.id, "25172");
        assert_eq!(entry.title, "My Mod");
        assert_eq!(entry.author.as_deref(), Some("Author"));
        assert_eq!(entry.version.as_deref(), Some("2.1.0"));
        assert_eq!(entry.categories, Some(vec!["Gameplay".to_owned()]));
        assert_eq!(entry.updated_at, Some(1_700_000_000));
        assert_eq!(
            entry.thumbnail.as_deref(),
            Some("https://images.example.invalid/mods/25172/screen.220.jpg")
        );
        assert_eq!(
            entry.page_url.as_deref(),
            Some("https://gamebanana.com/mods/25172")
        );
    }

    #[test]
    fn filters_out_non_mod_feed_records() {
        let mut missing_files = gamebanana_record();
        missing_files["_bHasFiles"] = Json::Bool(false);
        assert!(parse_gamebanana_record(&missing_files).is_none());

        let mut obsolete = gamebanana_record();
        obsolete["_bIsObsolete"] = Json::Bool(true);
        assert!(parse_gamebanana_record(&obsolete).is_none());

        let mut not_a_mod = gamebanana_record();
        not_a_mod["_sModelName"] = Json::String("Profile".to_owned());
        assert!(parse_gamebanana_record(&not_a_mod).is_none());
    }

    #[test]
    fn serialises_a_flat_files_registry_round_trip() {
        let temp = TempDir::new("registry");
        let mut registry = read_registry(&temp.path, "lighthouse");
        assert!(registry.is_empty());
        registry.insert(
            "1234".to_owned(),
            InstalledModRecord {
                version: Some("1.0.0".to_owned()),
                updated_at: Some(42),
                files: vec!["custom_mod.otr".to_owned(), "nested/mod.o2r".to_owned()],
            },
        );
        write_registry(&temp.path, "lighthouse", &registry).expect("write");
        let path = registry_path(&temp.path, "lighthouse");
        assert!(path.exists());
        let text = std::fs::read_to_string(&path).expect("read registry");
        assert!(text.contains("\"updatedAt\": 42"));
        assert!(text.contains("\"files\""));
        let reloaded = read_registry(&temp.path, "lighthouse");
        assert_eq!(reloaded.len(), 1);
        let record = &reloaded["1234"];
        assert_eq!(record.version.as_deref(), Some("1.0.0"));
        assert_eq!(record.updated_at, Some(42));
        assert_eq!(record.files.len(), 2);
    }

    #[test]
    fn reads_manifest_versions() {
        let temp = TempDir::new("manifest");
        let mod_dir = temp.path.join("mods").join("my_mod");
        std::fs::create_dir_all(&mod_dir).expect("mod dir");
        std::fs::write(mod_dir.join("manifest.json"), r#"{"version": "3.2.1"}"#).expect("manifest");
        assert_eq!(
            read_manifest_version(&temp.path.join("mods"), "my_mod").as_deref(),
            Some("3.2.1")
        );
        assert_eq!(
            read_manifest_version(&temp.path.join("mods"), "missing"),
            None
        );
    }

    #[test]
    fn prunes_empty_directories_only() {
        let temp = TempDir::new("prune");
        let mods_dir = temp.path.join("mods");
        std::fs::create_dir_all(mods_dir.join("empty").join("nested")).expect("dirs");
        std::fs::create_dir_all(mods_dir.join("keep")).expect("dirs");
        std::fs::write(mods_dir.join("keep").join("file.otr"), b"data").expect("file");
        prune_empty_dirs(&mods_dir);
        assert!(!mods_dir.join("empty").exists());
        assert!(mods_dir.join("keep").join("file.otr").exists());
        assert!(mods_dir.exists());
    }

    #[test]
    fn materializes_flat_files_from_an_extracted_archive() {
        let temp = TempDir::new("materialize");
        let staging = temp.path.join("staging");
        let mods_dir = temp.path.join("install").join("mods");
        std::fs::create_dir_all(staging.join("MyMod")).expect("staging dir");
        std::fs::write(staging.join("MyMod").join("custom.otr"), b"new").expect("file");
        std::fs::write(staging.join("MyMod").join("readme.txt"), b"text").expect("file");
        // A stale file from an earlier version gets replaced.
        std::fs::create_dir_all(&mods_dir).expect("mods dir");
        std::fs::write(mods_dir.join("custom.otr"), b"old").expect("stale file");

        let files =
            materialize_flat_files(&staging, &mods_dir, &[".otr".to_owned(), ".o2r".to_owned()])
                .expect("materialize");
        assert_eq!(files, vec!["custom.otr".to_owned()]);
        assert_eq!(
            std::fs::read(mods_dir.join("custom.otr")).expect("read"),
            b"new"
        );
        assert!(!mods_dir.join("readme.txt").exists());
    }

    #[test]
    fn materialize_rejects_baseroms() {
        let temp = TempDir::new("baseroms");
        let staging = temp.path.join("staging");
        std::fs::create_dir_all(staging.join("MyMod").join("baseroms")).expect("staging");
        std::fs::write(
            staging.join("MyMod").join("baseroms").join("rom.z64"),
            b"rom",
        )
        .expect("file");
        let error = materialize_flat_files(&staging, &temp.path.join("mods"), &[".otr".to_owned()])
            .expect_err("baseroms rejected");
        assert_eq!(error.code(), ErrorCode::ExtractFailed);
    }

    #[test]
    fn materialize_requires_matching_mod_files() {
        let temp = TempDir::new("no-mod-files");
        let staging = temp.path.join("staging");
        std::fs::create_dir_all(staging.join("MyMod")).expect("staging");
        std::fs::write(staging.join("MyMod").join("readme.txt"), b"text").expect("file");
        let error = materialize_flat_files(
            &staging,
            &temp.path.join("mods"),
            &[".otr".to_owned(), ".o2r".to_owned()],
        )
        .expect_err("no mod files");
        assert_eq!(error.code(), ErrorCode::ExtractFailed);
        assert!(error.to_string().contains(".otr, .o2r"));
    }

    #[test]
    fn picks_gamebanana_archives_preferring_zip() {
        let files = vec![
            GamebananaFile {
                name: "mod.tar.gz".to_owned(),
                url: "https://example.invalid/mod.tar.gz".to_owned(),
                version: None,
                added_at: 0,
            },
            GamebananaFile {
                name: "mod.zip".to_owned(),
                url: "https://example.invalid/mod.zip".to_owned(),
                version: None,
                added_at: 0,
            },
        ];
        assert_eq!(
            pick_gamebanana_file(&files).map(|file| file.name.as_str()),
            Some("mod.zip")
        );
        assert_eq!(archive_suffix("mod.zip"), ".zip");
        assert_eq!(archive_suffix("mod.tar.gz"), ".tar.gz");
        assert!(pick_gamebanana_file(&[]).is_none());
    }
}
