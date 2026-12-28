//! Port installation, ported from `src/main/services/installer.ts` on `main`.
//!
//! Flow: find the latest GitHub/GitLab release, pick the asset whose name
//! matches the port's platform pattern, download it into the app temp dir,
//! detect/extract the archive into a staging directory beside the install
//! directory, carry over `preserveOnUpdate` files (and, on a fresh install,
//! the newest uninstall backup), then swap the directories atomically with a
//! rollback if the second rename fails.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use globset::{GlobBuilder, GlobMatcher};
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;
use walkdir::WalkDir;

use crate::db::now_ms;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::models::{
    InstallProgress, InstallStage, InstalledPort, MainEvent, Platform, PortConfig, ReleaseAsset,
    ReleaseInfo, RepoHost,
};
use crate::registry;
use crate::services::downloader::{self, DownloadOptions};
use crate::services::extractor::{self, ArchiveKind};
use crate::services::http;
use crate::services::user_files;
use crate::state::AppState;

/// Where this port installs (per-port override or `<rootInstallDir>/<id>`).
pub fn resolve_install_dir(state: &AppState, port_id: &str) -> PathBuf {
    state.install_dir_for(port_id)
}

/// Refuses install directories that are shared or sensitive: the install root,
/// the user's home, the app data dir, or another installed port's directory. The
/// install swap deletes the target tree, so pointing an override at a shared
/// folder (the Settings dialog shows the root right above the override field)
/// would take unrelated installs, saves and mods with it. The uninstaller uses
/// the same guard.
pub fn ensure_install_dir_is_private(
    state: &AppState,
    port_id: &str,
    install_dir: &Path,
) -> AppResult<()> {
    use crate::paths::{absolute_path, same_path};
    let target = absolute_path(install_dir);
    let protected: [(PathBuf, &str); 3] = [
        (
            absolute_path(&state.root_install_dir()),
            "the shared install root",
        ),
        (absolute_path(&state.home_dir), "your home directory"),
        (
            absolute_path(&state.paths.data_dir),
            "the Portyoshka data directory",
        ),
    ];
    for (dir, label) in protected {
        if same_path(&dir, &target) {
            return Err(AppError::unknown(format!(
                "Refusing to install into \"{}\" because it is {label}. Choose a per-port install directory in Settings.",
                target.display()
            )));
        }
    }
    for installed in state.db.list_installed() {
        if installed.id == port_id {
            continue;
        }
        let other = absolute_path(Path::new(&installed.install_path));
        if same_path(&other, &target) {
            return Err(AppError::unknown(format!(
                "Refusing to install into \"{}\" because it already holds {}. Choose a per-port install directory in Settings.",
                target.display(),
                installed.id
            )));
        }
    }
    Ok(())
}

/// Removes `.staging-<ms>` / `.old-<ms>` siblings left behind by a crashed or
/// killed install, so they don't accumulate next to the install directory.
fn cleanup_stale_install_siblings(install_dir: &Path) {
    let (Some(parent), Some(name)) = (install_dir.parent(), install_dir.file_name()) else {
        return;
    };
    let name = name.to_string_lossy();
    let Ok(entries) = std::fs::read_dir(parent) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name().to_string_lossy().into_owned();
        if file_name.starts_with(&format!("{name}.staging-"))
            || file_name.starts_with(&format!("{name}.old-"))
        {
            remove_dir_all_quiet(&entry.path());
        }
    }
}

/// Emits `install-progress` events for one port. Cloned into the downloader and
/// extractor progress callbacks (which must be `'static`), hence the owned
/// `AppHandle` instead of a `&AppState`.
#[derive(Clone)]
struct ProgressEmitter {
    app: AppHandle,
    port_id: String,
}

impl ProgressEmitter {
    fn new(state: &AppState, port_id: &str) -> Self {
        Self {
            app: state.app.clone(),
            port_id: port_id.to_string(),
        }
    }

    fn emit(
        &self,
        stage: InstallStage,
        percent: f64,
        downloaded_bytes: u64,
        total_bytes: u64,
        message: Option<String>,
    ) {
        let progress = InstallProgress {
            port_id: self.port_id.clone(),
            stage,
            percent,
            downloaded_bytes,
            total_bytes,
            message,
        };
        let _ = self
            .app
            .emit("portyoshka:event", MainEvent::InstallProgress { progress });
    }
}

/// Downloads the latest release asset, extracts it, preserves user files from
/// the previous install and atomically swaps the staging directory into place.
pub async fn install_port(
    state: &AppState,
    port_id: &str,
    cancel: &CancellationToken,
) -> AppResult<InstalledPort> {
    let port = registry::get_port(port_id)
        .ok_or_else(|| AppError::unknown(format!("Unknown port: {port_id}")))?;
    let platform = state.platform;
    let executable_spec = port.executable.get(platform).cloned().ok_or_else(|| {
        AppError::new(
            ErrorCode::NoAsset,
            "This port has no configured executable for your OS.",
        )
    })?;

    let progress = ProgressEmitter::new(state, port_id);
    progress.emit(InstallStage::CheckingRelease, 0.0, 0, 0, None);

    let install_dir = resolve_install_dir(state, port_id);
    ensure_install_dir_is_private(state, port_id, &install_dir)?;
    cleanup_stale_install_siblings(&install_dir);

    let github_token = state.github_token();
    let release = http::get_latest_release(
        &state.http,
        &port.repo,
        github_token.as_deref(),
        port.repo_host.unwrap_or(RepoHost::Github),
    )
    .await?;

    let asset = pick_asset(
        &release.assets,
        port.asset_pattern.get(platform).map(String::as_str),
    )?;
    let kind = extractor::detect_archive_kind(&asset.name);

    let archive_path = state.paths.tmp_dir.join(format!(
        "{port_id}-{}-{}",
        release.tag,
        safe_file_name(&asset.name)
    ));
    let staging_dir = sibling_dir(&install_dir, "staging");
    let backup_dir = sibling_dir(&install_dir, "old");

    let outcome = stage_and_swap(
        state,
        port,
        &executable_spec,
        &progress,
        &release,
        asset,
        kind,
        &install_dir,
        &archive_path,
        &staging_dir,
        &backup_dir,
        cancel,
    )
    .await;

    // The TypeScript implementation cleans the archive up in `finally`.
    remove_file_quiet(&archive_path);

    match outcome {
        Ok(installed) => Ok(installed),
        Err(err) => {
            remove_dir_all_quiet(&staging_dir);
            Err(map_install_error(err))
        }
    }
}

/// `<installDir>.<kind>-<ms>`, mirroring the string concatenation in
/// `installer.ts`. The parent directory is created later by
/// `create_dir_all(staging)`.
fn sibling_dir(install_dir: &Path, kind: &str) -> PathBuf {
    PathBuf::from(format!("{}.{}-{}", install_dir.display(), kind, now_ms()))
}

/// Release asset names are remote data; strip path separators and anything else
/// that could escape the app's temp directory when used as a file name.
fn safe_file_name(name: &str) -> String {
    let last = name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or_default()
        .trim()
        .trim_start_matches('.');
    let cleaned: String = last
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_' | '+') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if cleaned.is_empty() {
        "asset".to_string()
    } else {
        cleaned
    }
}

#[allow(clippy::too_many_arguments)]
async fn stage_and_swap(
    state: &AppState,
    port: &PortConfig,
    executable_spec: &str,
    progress: &ProgressEmitter,
    release: &ReleaseInfo,
    asset: &ReleaseAsset,
    kind: ArchiveKind,
    install_dir: &Path,
    archive_path: &Path,
    staging_dir: &Path,
    backup_dir: &Path,
    cancel: &CancellationToken,
) -> AppResult<InstalledPort> {
    if cancel.is_cancelled() {
        return Err(install_cancelled());
    }

    progress.emit(
        InstallStage::Downloading,
        0.0,
        0,
        asset.size,
        Some(asset.name.clone()),
    );
    let mut kind = kind;
    {
        let download_emitter = progress.clone();
        let download_name = asset.name.clone();
        let on_progress: downloader::ProgressFn = Arc::new(move |downloaded: u64, total: u64| {
            let percent = if total > 0 {
                ((downloaded as f64 / total as f64) * 90.0).round()
            } else {
                0.0
            };
            download_emitter.emit(
                InstallStage::Downloading,
                percent,
                downloaded,
                total,
                Some(download_name.clone()),
            );
        });
        downloader::download_to_file(
            &state.http,
            &asset.browser_download_url,
            archive_path,
            DownloadOptions {
                expected_size: Some(asset.size),
                digest_sha256: asset.digest.clone(),
                on_progress: Some(on_progress),
                cancel: Some(cancel.clone()),
            },
        )
        .await?;
    }

    if kind == ArchiveKind::Unsupported {
        kind = extractor::detect_archive_kind_by_content(archive_path);
    }
    let is_archive = kind != ArchiveKind::Unsupported;

    remove_dir_all_quiet(staging_dir);
    std::fs::create_dir_all(staging_dir).map_err(install_io)?;

    if is_archive {
        progress.emit(InstallStage::Extracting, 90.0, asset.size, asset.size, None);
        match kind {
            ArchiveKind::Zip => {
                let extract_emitter = progress.clone();
                let on_extract: extractor::ProgressFn =
                    Arc::new(move |processed: u64, total: u64| {
                        let percent = if total > 0 {
                            90.0 + ((processed as f64 / total as f64) * 8.0).round()
                        } else {
                            90.0
                        };
                        extract_emitter.emit(
                            InstallStage::Extracting,
                            percent,
                            processed,
                            total,
                            None,
                        );
                    });
                extractor::extract_zip(archive_path, staging_dir, Some(on_extract)).await?;
            }
            ArchiveKind::TarGz => {
                // The TypeScript pass reports no total for tar extraction, so
                // the percent stays at the 90% baseline.
                let extract_emitter = progress.clone();
                let on_extract: extractor::ProgressFn =
                    Arc::new(move |processed: u64, _total: u64| {
                        extract_emitter.emit(InstallStage::Extracting, 90.0, processed, 0, None);
                    });
                extractor::extract_tar_gz(archive_path, staging_dir, Some(on_extract)).await?;
            }
            ArchiveKind::Unsupported => {
                return Err(AppError::new(
                    ErrorCode::ExtractUnsupported,
                    "Unsupported archive format",
                ));
            }
        }
        extractor::unpack_nested_archives(staging_dir).await?;
    } else {
        let target = staging_dir.join(&asset.name);
        std::fs::copy(archive_path, &target).map_err(install_io)?;
    }

    progress.emit(InstallStage::Finalizing, 99.0, 0, 0, None);

    let relative_to_executable = port
        .preserve_on_update_relative_to_executable
        .unwrap_or(false);
    let mut preserve_from: Option<PathBuf> = None;
    let mut preserve_into: Option<PathBuf> = None;
    if relative_to_executable {
        if install_dir.exists() {
            preserve_from = Some(executable_base_dir(state, install_dir, executable_spec)?);
        }
        preserve_into = Some(executable_base_dir(state, staging_dir, executable_spec)?);
    }
    preserve_user_files(
        install_dir,
        staging_dir,
        &port.preserve_on_update,
        preserve_from.as_deref(),
        preserve_into.as_deref(),
    )?;

    if !install_dir.exists() {
        if let Some(restore_from) = latest_backup_dir(&state.paths.data_dir, &port.id) {
            // Ports whose executable lives in a versioned subfolder must have
            // their backup remapped onto the new executable's folder.
            restore_backup(&restore_from, staging_dir, preserve_into.as_deref())?;
        }
    }

    // Validate the staged release *before* touching the working install: the
    // Electron build discovered a missing executable only after the old
    // directory had been swapped out and deleted, which lost the user's
    // previous (working) install when an asset was mis-packaged.
    resolve_executable(state.platform, staging_dir, executable_spec)?;

    if install_dir.exists() {
        remove_dir_all_quiet(backup_dir);
        std::fs::rename(install_dir, backup_dir).map_err(install_io)?;
    }
    if let Err(err) = std::fs::rename(staging_dir, install_dir) {
        if backup_dir.exists() && !install_dir.exists() {
            let _ = std::fs::rename(backup_dir, install_dir);
        }
        return Err(install_io(err));
    }

    // Finalize and only drop the old install once the new one is complete and
    // persisted; a failure here rolls back to the previous version instead of
    // leaving a half-installed tree.
    let finalize = (|| -> AppResult<InstalledPort> {
        let executable_path = resolve_executable(state.platform, install_dir, executable_spec)?;
        set_executable_permissions(state.platform, &executable_path)?;
        let installed = InstalledPort {
            id: port.id.clone(),
            version: release.tag.clone(),
            install_path: install_dir.to_string_lossy().into_owned(),
            executable_path: executable_path.to_string_lossy().into_owned(),
            updated_at: now_ms(),
        };
        state.db.upsert_installed(&installed)?;
        Ok(installed)
    })();
    let installed = match finalize {
        Ok(installed) => installed,
        Err(err) => {
            remove_dir_all_quiet(install_dir);
            if backup_dir.exists() {
                let _ = std::fs::rename(backup_dir, install_dir);
            }
            return Err(err);
        }
    };
    remove_dir_all_quiet(backup_dir);

    progress.emit(InstallStage::Done, 100.0, 0, 0, None);
    Ok(installed)
}

fn install_cancelled() -> AppError {
    AppError::new(ErrorCode::Cancelled, "Install cancelled")
}

fn with_detail(err: AppError, detail: Option<String>) -> AppError {
    match detail {
        Some(detail) if !detail.is_empty() => err.with_detail(detail),
        _ => err,
    }
}

fn install_io(err: std::io::Error) -> AppError {
    // ENOSPC on Unix, ERROR_DISK_FULL (112) / ERROR_HANDLE_DISK_FULL (39) on
    // Windows (both surface as ENOSPC in Node, which the TS build mapped).
    if matches!(err.raw_os_error(), Some(28) | Some(39) | Some(112)) {
        return AppError::new(
            ErrorCode::DiskFull,
            "Not enough disk space to finish the install.",
        )
        .with_detail(err.to_string());
    }
    AppError::new(ErrorCode::Unknown, "Install failed unexpectedly").with_detail(err.to_string())
}

fn map_install_error(err: AppError) -> AppError {
    let info = err.info();
    // Only a real cancellation should read as "Install cancelled"; errors that
    // surface *after* the user pressed Cancel keep their actual cause.
    if info.code == ErrorCode::Cancelled {
        return install_cancelled();
    }
    if info.code == ErrorCode::DiskFull {
        return with_detail(
            AppError::new(
                ErrorCode::DiskFull,
                "Not enough disk space to finish the install.",
            ),
            info.detail,
        );
    }
    with_detail(AppError::new(info.code, info.message), info.detail)
}

fn remove_dir_all_quiet(path: &Path) {
    let _ = std::fs::remove_dir_all(path);
}

fn remove_file_quiet(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn glob_matcher(pattern: &str, case_insensitive: bool) -> Option<GlobMatcher> {
    GlobBuilder::new(pattern)
        .literal_separator(true)
        .case_insensitive(case_insensitive)
        .backslash_escape(true)
        .build()
        .ok()
        .map(|glob| glob.compile_matcher())
}

fn pick_asset<'a>(
    assets: &'a [ReleaseAsset],
    pattern: Option<&str>,
) -> AppResult<&'a ReleaseAsset> {
    let Some(pattern) = pattern else {
        return Err(AppError::new(
            ErrorCode::NoAsset,
            "This port has no configured release asset for your OS.",
        ));
    };
    let found = glob_matcher(pattern, true).and_then(|matcher| {
        assets
            .iter()
            .find(|asset| matcher.is_match(asset.name.as_str()))
    });
    found.ok_or_else(|| {
        AppError::new(
            ErrorCode::NoAsset,
            format!(
                "No release asset matched the pattern \"{pattern}\" for your OS. \
                 The release may not publish a build for it."
            ),
        )
    })
}

fn has_glob_chars(value: &str) -> bool {
    value.chars().any(|character| {
        matches!(
            character,
            '*' | '?' | '[' | ']' | '{' | '}' | '(' | ')' | '!'
        )
    })
}

/// Resolves the port executable inside `install_dir`. The spec may be a plain
/// relative path or a glob matched case-insensitively on Windows.
fn resolve_executable(
    platform: Platform,
    install_dir: &Path,
    executable_spec: &str,
) -> AppResult<PathBuf> {
    if has_glob_chars(executable_spec) {
        let case_insensitive = platform == Platform::Windows;
        let mut matches: Vec<PathBuf> = Vec::new();
        if let Some(matcher) = glob_matcher(executable_spec, case_insensitive) {
            for entry in WalkDir::new(install_dir)
                .follow_links(false)
                .into_iter()
                .filter_map(Result::ok)
            {
                if !entry.file_type().is_file() {
                    continue;
                }
                let path = entry.path();
                let Ok(relative) = path.strip_prefix(install_dir) else {
                    continue;
                };
                if matcher.is_match(forward_slashes(relative)) {
                    matches.push(path.to_path_buf());
                }
            }
        }
        matches.sort();
        if let Some(found) = matches.into_iter().next() {
            return Ok(found);
        }
        return Err(AppError::new(
            ErrorCode::ExecutableMissing,
            format!(
                "The install finished but no executable matching \"{executable_spec}\" was found."
            ),
        ));
    }

    let candidate = install_dir.join(executable_spec);
    if !candidate.exists() {
        return Err(AppError::new(
            ErrorCode::ExecutableMissing,
            format!(
                "The install finished but the expected executable is missing: {executable_spec}"
            ),
        ));
    }
    Ok(candidate)
}

fn executable_base_dir(
    state: &AppState,
    install_dir: &Path,
    executable_spec: &str,
) -> AppResult<PathBuf> {
    let executable = resolve_executable(state.platform, install_dir, executable_spec)?;
    Ok(executable
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| install_dir.to_path_buf()))
}

fn forward_slashes(path: &Path) -> String {
    let mut out = String::new();
    for component in path.components() {
        if !out.is_empty() {
            out.push('/');
        }
        out.push_str(&component.as_os_str().to_string_lossy());
    }
    out
}

fn preserve_user_files(
    old_dir: &Path,
    staging_dir: &Path,
    patterns: &[String],
    old_base_dir: Option<&Path>,
    new_base_dir: Option<&Path>,
) -> AppResult<()> {
    if patterns.is_empty() || !old_dir.exists() {
        return Ok(());
    }
    for rel in user_files::collect_user_files(old_dir, patterns) {
        let source = old_dir.join(&rel);
        let relative_to_base = match (old_base_dir, new_base_dir) {
            (Some(old_base), _) if is_path_inside(old_base, &source) => {
                source.strip_prefix(old_base).ok().map(Path::to_path_buf)
            }
            _ => None,
        };
        let target = match (relative_to_base, new_base_dir) {
            (Some(relative), Some(new_base)) => new_base.join(relative),
            _ => staging_dir.join(&rel),
        };
        copy_file_creating_parents(&source, &target)?;
    }
    Ok(())
}

fn copy_file_creating_parents(source: &Path, target: &Path) -> AppResult<()> {
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(install_io)?;
    }
    std::fs::copy(source, target).map_err(install_io)?;
    Ok(())
}

/// The newest `dataDir/backups/<portId>/<version>-<ms>` directory, used to
/// restore user files when re-installing after an uninstall that kept them.
fn latest_backup_dir(data_dir: &Path, port_id: &str) -> Option<PathBuf> {
    let root = data_dir.join("backups").join(port_id);
    if !root.is_dir() {
        return None;
    }
    let entries = std::fs::read_dir(&root).ok()?;
    let mut candidates: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if !is_dir {
            continue;
        }
        let modified = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        candidates.push((modified, entry.path()));
    }
    candidates.sort_by_key(|(modified, _)| std::cmp::Reverse(*modified));
    candidates.into_iter().next().map(|(_, path)| path)
}

#[derive(Default, serde::Deserialize)]
struct BackupMetadata {
    #[serde(rename = "relativeToExecutable", default)]
    relative_to_executable: bool,
    #[serde(rename = "exeBase", default)]
    exe_base: Option<String>,
}

/// Maps a backup-relative path onto the new install. For ports whose executable
/// sits in a versioned subfolder, files stored under the old folder are moved
/// under the new one (the version in the folder name changes between releases);
/// everything else keeps its install-relative path.
fn remap_restore_target(
    relative: &Path,
    old_exe_base: Option<&Path>,
    new_exe_base: Option<&Path>,
) -> Option<PathBuf> {
    let old_base = old_exe_base.filter(|base| !base.as_os_str().is_empty())?;
    let new_base = new_exe_base?;
    let inside = relative.strip_prefix(old_base).ok()?;
    if inside.as_os_str().is_empty() {
        return None;
    }
    Some(new_base.join(inside))
}

/// Restores the newest `keepSettings` backup into the freshly extracted staging
/// directory.
fn restore_backup(
    backup_dir: &Path,
    staging_dir: &Path,
    new_exe_base: Option<&Path>,
) -> AppResult<()> {
    let metadata = std::fs::read(backup_dir.join("backup.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<BackupMetadata>(&bytes).ok())
        .unwrap_or_default();
    let old_exe_base = metadata
        .exe_base
        .as_deref()
        .map(Path::new)
        .filter(|base| !base.as_os_str().is_empty());
    for entry in WalkDir::new(backup_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(Result::ok)
    {
        let file_type = entry.file_type();
        if file_type.is_symlink() || !file_type.is_file() {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(backup_dir) else {
            continue;
        };
        // Metadata is bookkeeping, not user data.
        if relative == Path::new("backup.json") {
            continue;
        }
        let target = if metadata.relative_to_executable {
            remap_restore_target(relative, old_exe_base, new_exe_base)
                .unwrap_or_else(|| staging_dir.join(relative))
        } else {
            staging_dir.join(relative)
        };
        copy_file_creating_parents(entry.path(), &target)?;
    }
    Ok(())
}

/// Mirrors `isPathInside` from `installer.ts`: true when `candidate` is `parent`
/// itself or lives underneath it. Both paths are normalised lexically first so
/// a `..` segment cannot masquerade as being inside `parent`.
fn is_path_inside(parent: &Path, candidate: &Path) -> bool {
    let parent = crate::paths::normalize_path(parent);
    let candidate = crate::paths::normalize_path(candidate);
    candidate.strip_prefix(&parent).is_ok()
}

fn set_executable_permissions(platform: Platform, path: &Path) -> AppResult<()> {
    if platform == Platform::Windows {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(0o755);
        std::fs::set_permissions(path, permissions).map_err(install_io)?;
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::{
        glob_matcher, has_glob_chars, is_path_inside, latest_backup_dir, pick_asset,
        preserve_user_files, remap_restore_target, resolve_executable, safe_file_name,
    };
    use crate::error::ErrorCode;
    use crate::models::{Platform, ReleaseAsset};
    use crate::registry;

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_string(),
            browser_download_url: format!("https://example.invalid/{name}"),
            size: 10,
            digest: None,
            content_type: None,
        }
    }

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "portyoshka-installer-{}-{}-{}",
            std::process::id(),
            name,
            crate::db::now_ms()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn picks_assets_case_insensitively() {
        let assets = vec![
            asset("game-linux.tar.gz"),
            asset("Game-Win64-1.2.zip"),
            asset("game-windows-arm64.zip"),
        ];
        let picked = pick_asset(&assets, Some("*win64*.zip")).expect("asset");
        assert_eq!(picked.name, "Game-Win64-1.2.zip");

        assert_eq!(
            pick_asset(&assets, Some("*.tar.gz"))
                .map(|asset| asset.name.as_str())
                .ok(),
            Some("game-linux.tar.gz")
        );

        let missing = pick_asset(&assets, Some("*mac*.zip")).expect_err("no asset");
        assert_eq!(missing.code(), ErrorCode::NoAsset);
        assert!(missing
            .info()
            .message
            .contains("No release asset matched the pattern"));

        let unconfigured = pick_asset(&assets, None).expect_err("no pattern");
        assert_eq!(unconfigured.code(), ErrorCode::NoAsset);
    }

    #[test]
    fn shipwright_linux_selects_legacy_zip_and_standalone_appimage() {
        let port = registry::get_port("shipwright").expect("shipwright");
        let legacy = [
            asset("SoH-Ackbar-Delta-Mac.zip"),
            asset("SoH-Ackbar-Delta-Win64.zip"),
            asset("SoH-Ackbar-Delta-Linux.zip"),
        ];
        let current = [
            asset("SoH-Dewey-Delta-Mac.zip"),
            asset("SoH-Dewey-Delta-Win64.zip"),
            asset("SoH-Dewey-Delta.appimage"),
        ];
        let linux = port.asset_pattern.linux.as_deref();
        assert_eq!(
            pick_asset(&legacy, linux).expect("legacy ZIP").name,
            "SoH-Ackbar-Delta-Linux.zip"
        );
        assert_eq!(
            pick_asset(&current, linux)
                .expect("standalone AppImage")
                .name,
            "SoH-Dewey-Delta.appimage"
        );
        assert_eq!(
            pick_asset(&current, port.asset_pattern.windows.as_deref())
                .expect("Windows ZIP")
                .name,
            "SoH-Dewey-Delta-Win64.zip"
        );
        assert_eq!(
            pick_asset(&current, port.asset_pattern.macos.as_deref())
                .expect("macOS ZIP")
                .name,
            "SoH-Dewey-Delta-Mac.zip"
        );
        let unrelated = [
            asset("Other.appimage"),
            asset("SoH-Dewey-Delta.appimage.sha256"),
            asset("SoH-Dewey-Delta-Win64.zip"),
        ];
        assert_eq!(
            pick_asset(&unrelated, linux)
                .expect_err("no Linux asset")
                .code(),
            ErrorCode::NoAsset
        );
    }

    #[test]
    fn shipwright_linux_resolves_both_layouts_and_preserves_user_files_on_update() {
        let port = registry::get_port("shipwright").expect("shipwright");
        let spec = port.executable.linux.as_deref().expect("Linux executable");
        let root = temp_dir("shipwright-linux-layouts");
        let old = root.join("old");
        let staging = root.join("staging");
        fs::create_dir_all(&old).expect("old install");
        fs::create_dir_all(&staging).expect("staged install");

        fs::write(old.join("soh.appimage"), b"old executable").expect("legacy executable");
        fs::write(staging.join("Other.appimage"), b"unrelated").expect("unrelated appimage");
        fs::write(staging.join("SoH-Dewey-Delta.appimage.sha256"), b"checksum").expect("checksum");
        assert_eq!(
            resolve_executable(Platform::Linux, &old, spec).expect("legacy executable"),
            old.join("soh.appimage")
        );
        assert_eq!(
            resolve_executable(Platform::Linux, &staging, spec)
                .expect_err("no staged executable")
                .code(),
            ErrorCode::ExecutableMissing
        );

        fs::write(staging.join("SoH-Dewey-Delta.appimage"), b"new executable")
            .expect("standalone executable");
        let user_files = [
            "shipofharkinian.json",
            "shipofharkinian.ini",
            "oot.otr",
            "save.o2r",
            "mods/nested/mod.otr",
            "Randomizer/seed.json",
        ];
        for file in user_files {
            let path = old.join(file);
            fs::create_dir_all(path.parent().expect("file parent")).expect("user directory");
            fs::write(path, file.as_bytes()).expect("user file");
        }
        preserve_user_files(&old, &staging, &port.preserve_on_update, None, None)
            .expect("preserve user files");
        let executable =
            resolve_executable(Platform::Linux, &staging, spec).expect("staged AppImage");
        assert_eq!(executable, staging.join("SoH-Dewey-Delta.appimage"));
        assert_eq!(fs::read(executable).expect("new binary"), b"new executable");
        assert!(!staging.join("soh.appimage").exists());
        for file in user_files {
            assert_eq!(
                fs::read(staging.join(file)).expect("preserved file"),
                file.as_bytes()
            );
        }
        assert_eq!(
            fs::read(old.join("soh.appimage")).expect("old binary"),
            b"old executable"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn detects_glob_characters() {
        assert!(has_glob_chars("**/Snap64Recomp.exe"));
        assert!(has_glob_chars(
            "ZeldaALttPSNESRecomp-linux-*-x86_64.AppImage"
        ));
        assert!(has_glob_chars("file[ab].exe"));
        assert!(!has_glob_chars("pd-x86_64-windows/pd.x86_64.exe"));
        assert!(!has_glob_chars("soh.exe"));
    }

    #[test]
    fn executable_globs_match_relative_paths() {
        let snap = glob_matcher("**/Snap64Recomp.exe", false).expect("valid glob");
        assert!(snap.is_match("Snap64Recomp.exe"));
        assert!(snap.is_match("Snap64Recomp-v1.0.0/Snap64Recomp.exe"));
        assert!(!snap.is_match("Snap64Recomp-v1.0.0/snap64recomp.exe"));

        // Windows executable globs are case-insensitive, like `nocase`.
        let snap_nocase = glob_matcher("**/Snap64Recomp.exe", true).expect("valid glob");
        assert!(snap_nocase.is_match("Snap64Recomp-v1.0.0/SNAP64RECOMP.EXE"));

        let appimage = glob_matcher("ZeldaALttPSNESRecomp-linux-*-x86_64.AppImage", false)
            .expect("valid glob");
        assert!(appimage.is_match("ZeldaALttPSNESRecomp-linux-v0.6.1-x86_64.AppImage"));
        assert!(!appimage.is_match("ZeldaALttPSNESRecomp-linux-v0.6.1-x86_64.deb"));
    }

    #[test]
    fn path_inside_matches_the_typescript_helper() {
        let base = Path::new("/games/port");
        assert!(is_path_inside(base, Path::new("/games/port")));
        assert!(is_path_inside(base, Path::new("/games/port/sub/file.sav")));
        assert!(!is_path_inside(base, Path::new("/games/other/file.sav")));
        assert!(!is_path_inside(
            base,
            Path::new("/games/port.fake/file.sav")
        ));
        assert!(!is_path_inside(
            base,
            Path::new("/games/port/../other/file.sav")
        ));
    }

    #[test]
    fn picks_the_newest_uninstall_backup() {
        let data_dir = temp_dir("backups");
        assert_eq!(latest_backup_dir(&data_dir, "port"), None);

        let port_backups = data_dir.join("backups").join("port");
        fs::create_dir_all(port_backups.join("1.0.0-1000")).expect("older backup");
        fs::create_dir_all(port_backups.join("1.0.0-2000")).expect("newer backup");
        fs::write(port_backups.join("stray.txt"), b"x").expect("stray file");

        let latest = latest_backup_dir(&data_dir, "port").expect("backup dir");
        let name = latest
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        // Either backup can win when the filesystem timestamp resolution ties,
        // but it must always be one of the two directories.
        assert!(name == "1.0.0-1000" || name == "1.0.0-2000", "got {name}");

        let _ = fs::remove_dir_all(&data_dir);
    }

    #[test]
    fn remaps_backup_files_onto_the_new_executable_folder() {
        let old_base = Path::new("Snap64Recomp-v1.0.0");
        let new_base = Path::new("/staging/Snap64Recomp-v1.0.1");
        assert_eq!(
            remap_restore_target(
                Path::new("Snap64Recomp-v1.0.0/saves/slot1.sav"),
                Some(old_base),
                Some(new_base)
            ),
            Some(new_base.join("saves/slot1.sav"))
        );
        // A file outside the executable folder keeps its install-relative path.
        assert_eq!(
            remap_restore_target(Path::new("other/data.bin"), Some(old_base), Some(new_base)),
            None
        );
        // Backups from older builds have no metadata: copy as-is.
        assert_eq!(
            remap_restore_target(Path::new("saves/slot1.sav"), None, Some(new_base)),
            None
        );
        assert_eq!(
            remap_restore_target(
                Path::new("Snap64Recomp-v1.0.0"),
                Some(old_base),
                Some(new_base)
            ),
            None
        );
    }

    #[test]
    fn sanitizes_remote_asset_names() {
        assert_eq!(safe_file_name("game-Win64.zip"), "game-Win64.zip");
        assert_eq!(safe_file_name("../../evil.exe"), "evil.exe");
        assert_eq!(safe_file_name("folder\\nested.tar.gz"), "nested.tar.gz");
        assert_eq!(safe_file_name("..."), "asset");
        assert_eq!(safe_file_name(""), "asset");
    }
}
