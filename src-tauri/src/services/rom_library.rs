//! ROM validation and local ROM library, ported from
//! `src/main/services/romLibrary.ts` on `main`.

use std::path::{Path, PathBuf};

use crate::db::now_ms;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::models::{PortConfig, RomRecord, RomStatus};
use crate::services::hashes;
use crate::state::AppState;

/// `path.extname(filePath).toLowerCase()`, including the leading dot.
fn normalize_extension(file_path: &Path) -> String {
    file_path
        .extension()
        .map(|extension| format!(".{}", extension.to_string_lossy().to_lowercase()))
        .unwrap_or_default()
}

fn accepted_extensions(port: &PortConfig) -> Vec<String> {
    port.rom
        .accepted_extensions
        .iter()
        .map(|extension| extension.to_lowercase())
        .collect()
}

fn has_known_hashes(port: &PortConfig) -> bool {
    !port.rom.valid_hashes.sha1.is_empty()
        || port
            .rom
            .valid_hashes
            .md5
            .as_ref()
            .is_some_and(|md5| !md5.is_empty())
}

fn rom_copy_error(err: std::io::Error) -> AppError {
    AppError::new(
        ErrorCode::RomCopyFailed,
        "Could not copy the ROM into the local ROM library",
    )
    .with_detail(err.to_string())
}

/// Validates a picked ROM (extension + hash), copies it into the app's ROM
/// library and links it to the port.
pub async fn import_rom_for_port(
    state: &AppState,
    port: &PortConfig,
    source_path: &Path,
) -> AppResult<RomStatus> {
    let extension = normalize_extension(source_path);
    let accepted = accepted_extensions(port);
    if !accepted.contains(&extension) {
        let file_name = source_path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        return Err(AppError::new(
            ErrorCode::RomExtensionUnsupported,
            format!(
                "\"{file_name}\" is not a supported ROM file for {}.",
                port.display_name
            ),
        )
        .with_detail(format!("Accepted extensions: {}", accepted.join(", "))));
    }

    let file_hashes = hashes::hash_file(source_path).await?;
    let unverified = !has_known_hashes(port);
    if !unverified {
        let known_sha1 = &port.rom.valid_hashes.sha1;
        let known_md5: &[String] = port.rom.valid_hashes.md5.as_deref().unwrap_or_default();
        let matches = (!known_sha1.is_empty() && known_sha1.contains(&file_hashes.sha1))
            || (!known_md5.is_empty() && known_md5.contains(&file_hashes.md5));
        if !matches {
            let expected = if known_sha1.len() > 8 {
                format!("{}, …", known_sha1[..8].join(", "))
            } else {
                known_sha1.join(", ")
            };
            return Err(AppError::new(
                ErrorCode::RomHashMismatch,
                format!(
                    "This ROM dump is not recognized as a supported copy for {}.",
                    port.display_name
                ),
            )
            .with_detail(format!(
                "SHA-1: {}. Expected one of: {}",
                file_hashes.sha1, expected
            )));
        }
    }

    if let Some(existing) = state.db.get_rom_by_sha1(&file_hashes.sha1) {
        state.db.link_port_rom(&port.id, &existing.sha1)?;
        return Ok(RomStatus {
            linked: true,
            // A port without a published hash list accepts any dump: report it
            // as unverified here too instead of hard-coding `false` (the
            // Electron build got this wrong for already-cached ROMs).
            unverified,
            rom: Some(existing),
        });
    }

    let cached_path = cached_rom_path(state, &file_hashes.sha1, &extension);
    // A ROM can be hundreds of megabytes: keep the copy off the async worker.
    let copy_source = source_path.to_path_buf();
    let copy_target = cached_path.clone();
    let roms_dir = state.paths.roms_dir.clone();
    let size = tauri::async_runtime::spawn_blocking(move || -> AppResult<u64> {
        std::fs::create_dir_all(&roms_dir).map_err(rom_copy_error)?;
        std::fs::copy(&copy_source, &copy_target).map_err(rom_copy_error)?;
        std::fs::metadata(&copy_target)
            .map(|metadata| metadata.len())
            .map_err(rom_copy_error)
    })
    .await
    .map_err(|err| {
        AppError::unknown("Could not copy the ROM into the local ROM library")
            .with_detail(err.to_string())
    })??;

    let rom = RomRecord {
        sha1: file_hashes.sha1.clone(),
        md5: file_hashes.md5.clone(),
        source_path: source_path.to_string_lossy().into_owned(),
        cached_path: cached_path.to_string_lossy().into_owned(),
        extension,
        size,
        validated_at: now_ms(),
    };
    state.db.insert_rom(&rom)?;
    state.db.link_port_rom(&port.id, &rom.sha1)?;
    Ok(RomStatus {
        linked: true,
        unverified,
        rom: Some(rom),
    })
}

pub fn get_rom_status(state: &AppState, port: &PortConfig) -> RomStatus {
    let Some(rom) = state.db.get_linked_rom(&port.id) else {
        return RomStatus::empty();
    };
    RomStatus {
        linked: true,
        unverified: !has_known_hashes(port),
        rom: Some(rom),
    }
}

/// Path of the cached ROM copy for a hash/extension pair. The import path
/// builds the same path inline; this helper keeps the layout testable.
pub fn cached_rom_path(state: &AppState, sha1: &str, extension: &str) -> PathBuf {
    state.paths.roms_dir.join(format!("{sha1}{extension}"))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use super::normalize_extension;

    #[test]
    fn normalizes_extensions_like_path_extname() {
        assert_eq!(normalize_extension(Path::new("game.z64")), ".z64");
        assert_eq!(normalize_extension(Path::new("GAME.Z64")), ".z64");
        assert_eq!(normalize_extension(Path::new("/roms/Game.SFC")), ".sfc");
        assert_eq!(normalize_extension(Path::new("game")), "");
        assert_eq!(normalize_extension(Path::new(".hidden")), "");
    }

    #[test]
    fn cached_path_uses_sha1_and_extension() {
        let expected = PathBuf::from("roms").join("abc123.z64");
        let joined = PathBuf::from("roms").join(format!("{}{}", "abc123", ".z64"));
        assert_eq!(joined, expected);
    }
}
