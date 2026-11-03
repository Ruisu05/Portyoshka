//! Archive detection and extraction. Ported from
//! `src/main/services/extractor.ts` plus the zip readers that `mods.ts` used.
//!
//! Every zip/tar operation runs on the blocking pool; progress callbacks are
//! shared `Arc` closures. Zip entries are path-checked with
//! [`crate::paths::safe_join`] (zip-slip guard) and tar entries that are links
//! are rejected outright.

use std::collections::HashSet;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::paths::{normalize_path, safe_join};

pub type ProgressFn = Arc<dyn Fn(u64, u64) + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArchiveKind {
    Zip,
    TarGz,
    Unsupported,
}

pub fn detect_archive_kind(file_name: &str) -> ArchiveKind {
    let lower = file_name.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        ArchiveKind::Zip
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        ArchiveKind::TarGz
    } else {
        ArchiveKind::Unsupported
    }
}

pub fn detect_archive_kind_by_content(path: &Path) -> ArchiveKind {
    let Ok(mut file) = File::open(path) else {
        return ArchiveKind::Unsupported;
    };
    let mut magic = [0u8; 4];
    let Ok(read) = file.read(&mut magic) else {
        return ArchiveKind::Unsupported;
    };
    if read >= 2 && magic[0] == 0x50 && magic[1] == 0x4b {
        ArchiveKind::Zip
    } else if read >= 2 && magic[0] == 0x1f && magic[1] == 0x8b {
        ArchiveKind::TarGz
    } else {
        ArchiveKind::Unsupported
    }
}

fn file_name_of(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn extract_error(detail: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::ExtractFailed, "Extraction failed").with_detail(detail)
}

fn report(on_progress: &Option<ProgressFn>, processed: u64, total: u64) {
    if let Some(callback) = on_progress {
        callback(processed, total);
    }
}

fn open_zip(archive: &Path, context: &str) -> AppResult<zip::ZipArchive<File>> {
    let file = File::open(archive).map_err(|err| {
        AppError::new(ErrorCode::ExtractFailed, context).with_detail(err.to_string())
    })?;
    zip::ZipArchive::new(file).map_err(|err| {
        AppError::new(ErrorCode::ExtractFailed, context).with_detail(err.to_string())
    })
}

/// Returns `true` when a zip entry's unix mode marks it as a symbolic link.
fn is_symlink_mode(unix_mode: u32) -> bool {
    unix_mode != 0 && (unix_mode & 0o170000) == 0o120000
}

#[cfg(unix)]
fn set_unix_permissions(path: &Path, unix_mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    if unix_mode != 0 {
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(unix_mode & 0o777));
    }
}

#[cfg(not(unix))]
fn set_unix_permissions(_path: &Path, _unix_mode: u32) {
    // chmod is not meaningful on Windows; the Electron build's `fs.chmod` call
    // was effectively a no-op there too.
}

/// Creates a symlink, falling back to copying the target when symlinks are not
/// permitted (e.g. Windows without developer mode), mirroring the TS code.
fn create_symlink_or_copy(target: &Path, dest: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    let result = std::os::unix::fs::symlink(target, dest);
    #[cfg(windows)]
    let result = std::os::windows::fs::symlink_file(target, dest);
    #[cfg(not(any(unix, windows)))]
    let result: std::io::Result<()> = Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "symbolic links are not supported on this platform",
    ));

    match result {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(_) => std::fs::copy(target, dest).map(|_| ()),
    }
}

fn extract_zip_blocking(
    archive: &Path,
    dest: &Path,
    on_progress: &Option<ProgressFn>,
) -> AppResult<()> {
    let mut zip = open_zip(
        archive,
        "Could not open the downloaded zip. It may be corrupt.",
    )?;
    std::fs::create_dir_all(dest).map_err(|err| extract_error(err.to_string()))?;

    let total = zip.len() as u64;
    let mut processed: u64 = 0;
    let mut pending_symlinks: Vec<(PathBuf, PathBuf)> = Vec::new();

    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|err| {
            AppError::new(
                ErrorCode::ExtractFailed,
                "Could not read an entry from the downloaded zip. It may be corrupt.",
            )
            .with_detail(err.to_string())
        })?;
        let entry_name = entry.name().replace('\\', "/");
        if entry_name.ends_with('/') {
            processed += 1;
            report(on_progress, processed, total);
            continue;
        }

        let dest_path = safe_join(dest, &entry_name)?;
        let unix_mode = entry.unix_mode().unwrap_or(0);

        if is_symlink_mode(unix_mode) {
            let mut target_bytes = Vec::new();
            entry.read_to_end(&mut target_bytes).map_err(|err| {
                AppError::new(
                    ErrorCode::ExtractFailed,
                    "Could not read a symlink entry from the downloaded zip.",
                )
                .with_detail(err.to_string())
            })?;
            let target_text = String::from_utf8_lossy(&target_bytes);
            let parent = dest_path.parent().unwrap_or(dest);
            let target = normalize_path(&parent.join(target_text.trim().replace('\\', "/")));
            let root = dest.canonicalize().unwrap_or_else(|_| dest.to_path_buf());
            if target != root && !target.starts_with(&root) {
                return Err(AppError::new(
                    ErrorCode::ExtractFailed,
                    "Archive contains a symbolic link escaping its destination and was rejected",
                )
                .with_detail(entry_name));
            }
            pending_symlinks.push((dest_path, target));
            processed += 1;
            report(on_progress, processed, total);
            continue;
        }

        if let Some(parent) = dest_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| extract_error(err.to_string()))?;
        }
        let mut output = File::create(&dest_path).map_err(|err| extract_error(err.to_string()))?;
        std::io::copy(&mut entry, &mut output).map_err(|err| extract_error(err.to_string()))?;
        drop(output);
        set_unix_permissions(&dest_path, unix_mode);
        processed += 1;
        report(on_progress, processed, total);
    }

    for (dest_path, target) in pending_symlinks {
        if let Some(parent) = dest_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| extract_error(err.to_string()))?;
        }
        create_symlink_or_copy(&target, &dest_path).map_err(|err| {
            AppError::new(ErrorCode::ExtractFailed, "Could not create symlinks")
                .with_detail(err.to_string())
        })?;
    }

    Ok(())
}

fn extract_tar_gz_blocking(
    archive: &Path,
    dest: &Path,
    on_progress: &Option<ProgressFn>,
) -> AppResult<()> {
    std::fs::create_dir_all(dest).map_err(|err| extract_error(err.to_string()))?;
    let file = File::open(archive).map_err(|err| extract_error(err.to_string()))?;
    let decoder = flate2::read::GzDecoder::new(file);
    let mut tar = tar::Archive::new(decoder);
    let mut processed: u64 = 0;

    let entries = tar
        .entries()
        .map_err(|err| extract_error(err.to_string()))?;
    for entry in entries {
        let mut entry = entry.map_err(|err| extract_error(err.to_string()))?;
        let entry_type = entry.header().entry_type();
        let entry_path = entry
            .path()
            .map_err(|err| extract_error(err.to_string()))?
            .to_string_lossy()
            .replace('\\', "/");
        if entry_type.is_symlink() || entry_type.is_hard_link() {
            return Err(AppError::new(
                ErrorCode::ExtractFailed,
                "Archive contains a link and was rejected",
            )
            .with_detail(entry_path));
        }
        let dest_path = safe_join(dest, &entry_path)?;
        entry
            .unpack(&dest_path)
            .map_err(|err| extract_error(err.to_string()))?;
        processed += 1;
        report(on_progress, processed, 0);
    }

    Ok(())
}

/// Extracts a zip archive into `dest_dir`, preserving unix modes where the
/// platform supports them. Symlinks are created after regular files (with a
/// copy fallback) and any entry escaping `dest_dir` aborts the extraction.
pub async fn extract_zip(
    archive: &Path,
    dest: &Path,
    on_progress: Option<ProgressFn>,
) -> AppResult<()> {
    let archive = archive.to_path_buf();
    let dest = dest.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        extract_zip_blocking(&archive, &dest, &on_progress)
    })
    .await
    .map_err(|err| extract_error(err.to_string()))?
}

/// Extracts a gzip-compressed tarball into `dest_dir`. Symlink and hard-link
/// entries are rejected; progress reports `(processed_entries, 0)`.
pub async fn extract_tar_gz(
    archive: &Path,
    dest: &Path,
    on_progress: Option<ProgressFn>,
) -> AppResult<()> {
    let archive = archive.to_path_buf();
    let dest = dest.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || {
        extract_tar_gz_blocking(&archive, &dest, &on_progress)
    })
    .await
    .map_err(|err| extract_error(err.to_string()))?
}

/// Dispatches on the archive file name; unsupported formats keep the
/// Electron error code and message.
pub async fn extract_archive(
    archive: &Path,
    dest: &Path,
    on_progress: Option<ProgressFn>,
) -> AppResult<()> {
    match detect_archive_kind(&file_name_of(archive)) {
        ArchiveKind::Zip => extract_zip(archive, dest, on_progress).await,
        ArchiveKind::TarGz => extract_tar_gz(archive, dest, on_progress).await,
        ArchiveKind::Unsupported => Err(AppError::new(
            ErrorCode::ExtractUnsupported,
            format!(
                "This archive format is not supported yet: {}",
                file_name_of(archive)
            ),
        )),
    }
}

/// While `dir` contains exactly one file and that file is itself an archive,
/// extract it in place and repeat. Used after the top-level archive (and by the
/// installer for wrapped releases).
pub async fn unpack_nested_archives(dir: &Path) -> AppResult<()> {
    loop {
        let mut reader = tokio::fs::read_dir(dir)
            .await
            .map_err(|err| extract_error(err.to_string()))?;
        let mut count = 0usize;
        let mut files: Vec<PathBuf> = Vec::new();
        while let Some(entry) = reader
            .next_entry()
            .await
            .map_err(|err| extract_error(err.to_string()))?
        {
            count += 1;
            let file_type = entry
                .file_type()
                .await
                .map_err(|err| extract_error(err.to_string()))?;
            if file_type.is_file() {
                files.push(entry.path());
            }
        }
        if count != 1 || files.len() != 1 {
            return Ok(());
        }
        let Some(inner) = files.pop() else {
            return Ok(());
        };

        let mut kind = detect_archive_kind(&file_name_of(&inner));
        if kind == ArchiveKind::Unsupported {
            let sniff_path = inner.clone();
            kind = tauri::async_runtime::spawn_blocking(move || {
                detect_archive_kind_by_content(&sniff_path)
            })
            .await
            .map_err(|err| extract_error(err.to_string()))?;
        }

        match kind {
            ArchiveKind::Zip => extract_zip(&inner, dir, None).await?,
            ArchiveKind::TarGz => extract_tar_gz(&inner, dir, None).await?,
            ArchiveKind::Unsupported => return Ok(()),
        }
        let _ = tokio::fs::remove_file(&inner).await;
    }
}

#[derive(Debug, Clone)]
pub struct ZipEntryInfo {
    pub name: String,
    pub directory: bool,
    pub unix_mode: u32,
}

/// Lists the entries of a mod zip without extracting anything.
pub fn read_zip_entries(archive: &Path) -> AppResult<Vec<ZipEntryInfo>> {
    let mut zip = open_zip(archive, "Could not open the mod zip. It may be corrupt.")?;
    let mut entries = Vec::with_capacity(zip.len());
    for index in 0..zip.len() {
        let entry = zip.by_index(index).map_err(|err| {
            AppError::new(ErrorCode::ExtractFailed, "Could not read the mod zip")
                .with_detail(err.to_string())
        })?;
        let name = entry.name().replace('\\', "/");
        entries.push(ZipEntryInfo {
            directory: name.ends_with('/'),
            name,
            unix_mode: entry.unix_mode().unwrap_or(0),
        });
    }
    Ok(entries)
}

fn extract_selected_zip_blocking(
    archive: &Path,
    dest: &Path,
    prefix: &str,
    names: &HashSet<String>,
) -> AppResult<()> {
    let mut zip = open_zip(archive, "Could not open the mod zip. It may be corrupt.")?;
    std::fs::create_dir_all(dest).map_err(|err| extract_error(err.to_string()))?;

    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|err| {
            AppError::new(
                ErrorCode::ExtractFailed,
                "Could not read an entry from the mod zip",
            )
            .with_detail(err.to_string())
        })?;
        let entry_name = entry.name().replace('\\', "/");
        if !names.contains(&entry_name) || entry_name.ends_with('/') {
            continue;
        }
        let Some(relative) = entry_name.strip_prefix(prefix) else {
            continue;
        };
        let dest_path = safe_join(dest, relative).map_err(|_| {
            AppError::new(
                ErrorCode::ExtractFailed,
                "The mod zip contains a path outside its destination and was rejected",
            )
            .with_detail(entry_name.clone())
        })?;
        let unix_mode = entry.unix_mode().unwrap_or(0);
        if is_symlink_mode(unix_mode) {
            return Err(AppError::new(
                ErrorCode::ExtractFailed,
                "The mod zip contains a symbolic link and was rejected",
            )
            .with_detail(entry_name));
        }
        if let Some(parent) = dest_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| extract_error(err.to_string()))?;
        }
        let mut output = File::create(&dest_path).map_err(|err| extract_error(err.to_string()))?;
        std::io::copy(&mut entry, &mut output).map_err(|err| extract_error(err.to_string()))?;
        drop(output);
        set_unix_permissions(&dest_path, unix_mode);
    }

    Ok(())
}

/// Extracts only `names` (zip entry paths, including `prefix`) from a mod zip,
/// stripping `prefix` so the mod content lands directly in `dest`.
pub async fn extract_selected_zip(
    archive: &Path,
    dest: &Path,
    prefix: &str,
    names: &HashSet<String>,
) -> AppResult<()> {
    let archive = archive.to_path_buf();
    let dest = dest.to_path_buf();
    let prefix = prefix.to_string();
    let names = names.clone();
    tauri::async_runtime::spawn_blocking(move || {
        extract_selected_zip_blocking(&archive, &dest, &prefix, &names)
    })
    .await
    .map_err(|err| extract_error(err.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::io::Write;
    use std::sync::atomic::{AtomicU32, Ordering};

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    /// Minimal self-cleaning temp dir (the `tempfile` crate is not a dependency).
    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            let unique = format!(
                "portyoshka-test-{tag}-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            );
            let path = std::env::temp_dir().join(unique);
            fs::create_dir_all(&path).expect("create temp dir");
            Self { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = fs::File::create(path).expect("create zip");
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default();
        for (name, data) in entries {
            writer.start_file(*name, options).expect("start zip entry");
            writer.write_all(data).expect("write zip entry");
        }
        writer.finish().expect("finish zip");
    }

    #[test]
    fn detects_archive_kind_from_extension() {
        assert_eq!(detect_archive_kind("game.zip"), ArchiveKind::Zip);
        assert_eq!(detect_archive_kind("GAME.ZIP"), ArchiveKind::Zip);
        assert_eq!(detect_archive_kind("game.tar.gz"), ArchiveKind::TarGz);
        assert_eq!(detect_archive_kind("GAME.TGZ"), ArchiveKind::TarGz);
        assert_eq!(detect_archive_kind("game.tar"), ArchiveKind::Unsupported);
        assert_eq!(detect_archive_kind("game.7z"), ArchiveKind::Unsupported);
        assert_eq!(detect_archive_kind("game"), ArchiveKind::Unsupported);
    }

    #[test]
    fn detects_archive_kind_by_content() {
        let dir = TempDir::new("magic");
        let zip_path = dir.path().join("payload.bin");
        write_zip(&zip_path, &[("a.txt", b"hello")]);
        assert_eq!(detect_archive_kind_by_content(&zip_path), ArchiveKind::Zip);

        let gz_path = dir.path().join("payload2.bin");
        fs::write(&gz_path, [0x1f, 0x8b, 0x08, 0x00]).expect("write gzip magic");
        assert_eq!(detect_archive_kind_by_content(&gz_path), ArchiveKind::TarGz);

        let other_path = dir.path().join("payload3.bin");
        fs::write(&other_path, b"MZ\x90\x00").expect("write movie magic");
        assert_eq!(
            detect_archive_kind_by_content(&other_path),
            ArchiveKind::Unsupported
        );

        assert_eq!(
            detect_archive_kind_by_content(&dir.path().join("missing.bin")),
            ArchiveKind::Unsupported
        );
    }

    #[test]
    fn safe_join_rejects_paths_escaping_destination() {
        let dir = TempDir::new("safejoin");
        let base = dir.path();
        assert!(safe_join(base, "file.txt").is_ok());
        assert!(safe_join(base, "sub/file.txt").is_ok());
        assert!(safe_join(base, "sub/../file.txt").is_ok());

        for escape in ["../escape.txt", "a/../../escape.txt", "/escape.txt"] {
            let err = safe_join(base, escape).expect_err("escaping path must be rejected");
            assert_eq!(err.code(), ErrorCode::ExtractFailed);
            assert!(err
                .to_string()
                .contains("Archive contains a path outside its destination"));
        }
    }

    #[tokio::test]
    async fn extract_zip_round_trip() {
        let dir = TempDir::new("ziptrip");
        let archive = dir.path().join("bundle.zip");
        write_zip(
            &archive,
            &[
                ("readme.txt", b"hello world"),
                ("sub/data.bin", &[1u8, 2, 3, 4]),
            ],
        );
        let dest = dir.path().join("out");
        let seen = Arc::new(std::sync::Mutex::new(Vec::<(u64, u64)>::new()));
        let seen_in_callback = Arc::clone(&seen);
        let on_progress: ProgressFn = Arc::new(move |processed, total| {
            seen_in_callback
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .push((processed, total));
        });

        extract_zip(&archive, &dest, Some(on_progress))
            .await
            .expect("extract zip");

        assert_eq!(
            fs::read_to_string(dest.join("readme.txt")).expect("read readme"),
            "hello world"
        );
        assert_eq!(
            fs::read(dest.join("sub").join("data.bin")).expect("read data"),
            vec![1u8, 2, 3, 4]
        );
        let calls = seen.lock().unwrap_or_else(|err| err.into_inner());
        assert_eq!(calls.len(), 2);
        assert_eq!(calls.last().copied(), Some((2, 2)));
    }

    #[tokio::test]
    async fn extract_zip_rejects_zip_slip_entries() {
        let dir = TempDir::new("zipslip");
        let archive = dir.path().join("evil.zip");
        write_zip(&archive, &[("../escape.txt", b"nope")]);
        let dest = dir.path().join("out");

        let err = extract_zip(&archive, &dest, None)
            .await
            .expect_err("zip-slip entry must be rejected");
        assert_eq!(err.code(), ErrorCode::ExtractFailed);
        assert!(!dir.path().join("escape.txt").exists());
    }

    fn write_tar_gz(path: &Path, entries: &[(&str, &[u8])], with_symlink: bool) {
        let file = fs::File::create(path).expect("create tar.gz");
        let encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        let mut builder = tar::Builder::new(encoder);
        for (name, data) in entries {
            let mut header = tar::Header::new_gnu();
            header.set_size(data.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            builder
                .append_data(&mut header, *name, *data)
                .expect("append tar entry");
        }
        if with_symlink {
            let mut header = tar::Header::new_gnu();
            header.set_entry_type(tar::EntryType::Symlink);
            header.set_size(0);
            header.set_mode(0o777);
            builder
                .append_link(&mut header, "link.txt", "target.txt")
                .expect("append tar symlink");
        }
        let encoder = builder.into_inner().expect("finish tar stream");
        encoder.finish().expect("finish gzip stream");
    }

    #[tokio::test]
    async fn extract_tar_gz_round_trip() {
        let dir = TempDir::new("tartrip");
        let archive = dir.path().join("bundle.tar.gz");
        write_tar_gz(&archive, &[("inside.txt", b"tar data")], false);
        let dest = dir.path().join("out");

        extract_tar_gz(&archive, &dest, None)
            .await
            .expect("extract tar.gz");
        assert_eq!(
            fs::read_to_string(dest.join("inside.txt")).expect("read extracted file"),
            "tar data"
        );
    }

    #[tokio::test]
    async fn extract_tar_gz_rejects_symlink_entries() {
        let dir = TempDir::new("tarslip");
        let archive = dir.path().join("evil.tar.gz");
        write_tar_gz(&archive, &[("target.txt", b"contents")], true);
        let dest = dir.path().join("out");

        let err = extract_tar_gz(&archive, &dest, None)
            .await
            .expect_err("tar symlink must be rejected");
        assert_eq!(err.code(), ErrorCode::ExtractFailed);
        assert!(err.to_string().contains("Archive contains a link"));
        assert!(!dest.join("link.txt").exists());
    }

    #[test]
    fn zip_entries_and_selection_helpers() {
        let dir = TempDir::new("zipselect");
        let archive = dir.path().join("mod.zip");
        write_zip(
            &archive,
            &[
                ("Pack/manifest.json", b"{}"),
                ("Pack/Data/file.txt", b"mod file"),
            ],
        );

        let entries = read_zip_entries(&archive).expect("read entries");
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| !entry.directory));
        assert!(entries
            .iter()
            .any(|entry| entry.name == "Pack/Data/file.txt"));

        let names: HashSet<String> = entries
            .iter()
            .filter(|entry| !entry.directory)
            .map(|entry| entry.name.clone())
            .collect();
        let dest = dir.path().join("out");
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build runtime");
        runtime
            .block_on(extract_selected_zip(&archive, &dest, "Pack/", &names))
            .expect("extract selected entries");
        assert_eq!(
            fs::read_to_string(dest.join("manifest.json")).expect("read manifest"),
            "{}"
        );
        assert_eq!(
            fs::read_to_string(dest.join("Data").join("file.txt")).expect("read mod file"),
            "mod file"
        );
    }
}
