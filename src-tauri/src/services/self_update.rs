//! Self-update flow: fetch Portyoshka's newest GitHub release, download the
//! right installer for this platform and either replace the running AppImage
//! (then relaunch it), start the Windows installer, open the Linux package or
//! fall back to the releases page on macOS. Mirrors `selfUpdater.ts`.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;

use tauri::Emitter;
use tauri_plugin_opener::OpenerExt;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::models::{
    MainEvent, Platform, ReleaseAsset, RepoHost, SelfUpdateProgress, SelfUpdateStage,
};
use crate::services::downloader::{self, DownloadOptions, ProgressFn};
use crate::services::http;
use crate::state::AppState;

pub const SELF_REPO: &str = "Ruisu05/Portyoshka";
pub const SELF_RELEASES_URL: &str = "https://github.com/Ruisu05/Portyoshka/releases";

fn is_app_image() -> bool {
    std::env::var_os("APPIMAGE")
        .map(|value| !value.is_empty())
        .unwrap_or(false)
}

/// Picks the installer asset for the platform; `app_image` selects between the
/// AppImage and the `.deb` on Linux (the Electron build keys off `$APPIMAGE`).
fn pick_asset(
    platform: Platform,
    assets: &[ReleaseAsset],
    app_image: bool,
) -> Option<&ReleaseAsset> {
    let find_ending = |suffix: &str| {
        assets
            .iter()
            .find(|asset| asset.name.to_lowercase().ends_with(suffix))
    };
    match platform {
        Platform::Windows => find_ending("-windows-setup.exe"),
        Platform::Linux => {
            if app_image {
                find_ending("-linux.appimage")
            } else {
                find_ending("-linux.deb")
            }
        }
        Platform::Macos => assets.iter().find(|asset| {
            let lower = asset.name.to_lowercase();
            lower.ends_with(".zip") && lower.contains("darwin")
        }),
    }
}

fn emit_progress(
    state: &AppState,
    stage: SelfUpdateStage,
    percent: f64,
    downloaded_bytes: u64,
    total_bytes: u64,
    message: Option<String>,
) {
    state.emit(MainEvent::SelfUpdateProgress {
        progress: SelfUpdateProgress {
            stage,
            percent,
            downloaded_bytes,
            total_bytes,
            message,
        },
    });
}

async fn download_asset(state: &AppState, asset: &ReleaseAsset) -> AppResult<PathBuf> {
    let dest = state.paths.tmp_dir.join(&asset.name);
    emit_progress(
        state,
        SelfUpdateStage::Downloading,
        0.0,
        0,
        asset.size,
        Some(asset.name.clone()),
    );

    // The progress callback can be invoked from another thread, so it clones the
    // app handle instead of borrowing the state.
    let app = state.app.clone();
    let asset_name = asset.name.clone();
    let on_progress: ProgressFn = Arc::new(move |downloaded: u64, total: u64| {
        let percent = if total > 0 {
            ((downloaded as f64 / total as f64) * 100.0).round()
        } else {
            0.0
        };
        let _ = app.emit(
            "portyoshka:event",
            MainEvent::SelfUpdateProgress {
                progress: SelfUpdateProgress {
                    stage: SelfUpdateStage::Downloading,
                    percent,
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    message: Some(asset_name.clone()),
                },
            },
        );
    });

    downloader::download_to_file(
        &state.http,
        &asset.browser_download_url,
        &dest,
        DownloadOptions {
            expected_size: Some(asset.size),
            digest_sha256: asset.digest.clone(),
            on_progress: Some(on_progress),
            cancel: None,
        },
    )
    .await?;
    Ok(dest)
}

fn app_image_path() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

#[cfg(unix)]
fn mark_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_mode(0o755);
    std::fs::set_permissions(path, permissions)
}

#[cfg(not(unix))]
fn mark_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// chmod 755 the downloaded AppImage, copy it next to the running one and
/// rename it over the top (the running image keeps its inode alive).
fn replace_running_app_image(downloaded: &Path, app_image: &Path) -> AppResult<()> {
    mark_executable(downloaded)
        .map_err(|err| AppError::io("Could not mark the new AppImage executable", err))?;
    let mut staged_name = app_image.as_os_str().to_owned();
    staged_name.push(".new");
    let staged = PathBuf::from(staged_name);
    std::fs::copy(downloaded, &staged)
        .map_err(|err| AppError::io("Could not stage the new AppImage", err))?;
    std::fs::rename(&staged, app_image)
        .map_err(|err| AppError::io("Could not replace the running AppImage", err))?;
    Ok(())
}

/// Starts a program detached with no inherited stdio (the app exits right after).
fn spawn_detached(path: &Path) -> AppResult<()> {
    Command::new(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map(|_child| ())
        .map_err(|err| {
            AppError::unknown("Could not start the downloaded installer")
                .with_detail(err.to_string())
        })
}

/// Downloads the newest Portyoshka installer/AppImage and launches it, then
/// exits the app when the platform needs a restart to apply the update.
pub async fn perform_self_update(state: &AppState) -> AppResult<()> {
    let release = http::get_latest_release(
        &state.http,
        SELF_REPO,
        state.github_token().as_deref(),
        RepoHost::Github,
    )
    .await?;
    let asset = pick_asset(state.platform, &release.assets, is_app_image()).ok_or_else(|| {
        AppError::new(
            ErrorCode::NoAsset,
            format!(
                "No installer for your OS in release {}. Check the releases page.",
                release.tag
            ),
        )
    })?;

    if state.platform == Platform::Linux {
        if let Some(app_image) = app_image_path() {
            let downloaded = download_asset(state, asset).await?;
            emit_progress(state, SelfUpdateStage::Preparing, 100.0, 0, 0, None);
            replace_running_app_image(&downloaded, &app_image)?;
            spawn_detached(&app_image)?;
            state.app.exit(0);
            return Ok(());
        }
        let downloaded = download_asset(state, asset).await?;
        emit_progress(state, SelfUpdateStage::Opening, 100.0, 0, 0, None);
        state
            .app
            .opener()
            .open_path(downloaded.to_string_lossy().into_owned(), None::<&str>)
            .map_err(|err| {
                AppError::unknown("Could not open the downloaded installer")
                    .with_detail(err.to_string())
            })?;
        return Ok(());
    }

    if state.platform == Platform::Windows {
        let downloaded = download_asset(state, asset).await?;
        emit_progress(state, SelfUpdateStage::Opening, 100.0, 0, 0, None);
        spawn_detached(&downloaded)?;
        state.app.exit(0);
        return Ok(());
    }

    // macOS: the app bundle cannot replace itself, so open the releases page.
    state
        .app
        .opener()
        .open_url(SELF_RELEASES_URL, None::<&str>)
        .map_err(|err| {
            AppError::unknown("Could not open the releases page").with_detail(err.to_string())
        })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asset(name: &str) -> ReleaseAsset {
        ReleaseAsset {
            name: name.to_owned(),
            browser_download_url: format!("https://example.invalid/{name}"),
            size: 10,
            digest: None,
            content_type: None,
        }
    }

    #[test]
    fn picks_the_windows_setup_installer() {
        let assets = vec![
            asset("Portyoshka-1.3.8-Windows-Setup.exe"),
            asset("Portyoshka-1.3.8-Linux.deb"),
        ];
        let picked = pick_asset(Platform::Windows, &assets, false).expect("windows asset");
        assert_eq!(picked.name, "Portyoshka-1.3.8-Windows-Setup.exe");
    }

    #[test]
    fn picks_the_linux_package_for_the_current_build_kind() {
        let assets = vec![
            asset("Portyoshka-1.3.8-Linux.AppImage"),
            asset("Portyoshka-1.3.8-Linux.deb"),
        ];
        let appimage = pick_asset(Platform::Linux, &assets, true).expect("appimage");
        assert_eq!(appimage.name, "Portyoshka-1.3.8-Linux.AppImage");
        let deb = pick_asset(Platform::Linux, &assets, false).expect("deb");
        assert_eq!(deb.name, "Portyoshka-1.3.8-Linux.deb");
    }

    #[test]
    fn picks_the_macos_zip() {
        let assets = vec![
            asset("Portyoshka-1.3.8-Linux.deb"),
            asset("Portyoshka-1.3.8-darwin-arm64.zip"),
        ];
        let picked = pick_asset(Platform::Macos, &assets, false).expect("dmg");
        assert_eq!(picked.name, "Portyoshka-1.3.8-darwin-arm64.zip");
        let no_zip = vec![asset("Portyoshka-1.3.8-darwin-arm64.dmg")];
        assert!(pick_asset(Platform::Macos, &no_zip, false).is_none());
    }

    #[test]
    fn asset_patterns_are_case_insensitive() {
        let assets = vec![asset("Portyoshka-1.3.8-WINDOWS-SETUP.EXE")];
        assert!(pick_asset(Platform::Windows, &assets, false).is_some());
        let linux = vec![asset("Portyoshka-1.3.8-linux.DEB")];
        assert!(pick_asset(Platform::Linux, &linux, false).is_some());
    }

    #[test]
    fn reports_when_no_asset_matches() {
        let assets = vec![asset("Portyoshka-1.3.8-Linux.deb")];
        assert!(pick_asset(Platform::Windows, &assets, false).is_none());
    }

    #[test]
    fn exposes_the_releases_page() {
        assert_eq!(
            SELF_RELEASES_URL,
            "https://github.com/Ruisu05/Portyoshka/releases"
        );
        assert_eq!(SELF_REPO, "Ruisu05/Portyoshka");
    }
}
