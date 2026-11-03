//! ROM hashing. Ported from `src/main/services/hashes.ts`: one pass over the
//! file feeds both MD5 and SHA-1 (the registry validates either).

use std::io::Read;
use std::path::Path;

use crate::error::{AppError, AppResult, ErrorCode};

#[derive(Debug, Clone)]
pub struct FileHashes {
    pub md5: String,
    pub sha1: String,
}

fn read_failed(detail: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::RomReadFailed, "Could not read the selected file").with_detail(detail)
}

fn hash_file_blocking(path: &Path) -> AppResult<FileHashes> {
    use md5::Md5;
    use sha1::Sha1;
    use sha2::Digest;

    let mut file = std::fs::File::open(path).map_err(|err| read_failed(err.to_string()))?;
    let mut md5 = Md5::new();
    let mut sha1 = Sha1::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        let read = file
            .read(&mut buffer)
            .map_err(|err| read_failed(err.to_string()))?;
        if read == 0 {
            break;
        }
        md5.update(&buffer[..read]);
        sha1.update(&buffer[..read]);
    }
    Ok(FileHashes {
        md5: hex::encode(md5.finalize()),
        sha1: hex::encode(sha1.finalize()),
    })
}

/// Streams a file once and returns both hashes (ROM validation needs both).
pub async fn hash_file(path: &Path) -> AppResult<FileHashes> {
    let path = path.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || hash_file_blocking(&path))
        .await
        .map_err(|err| read_failed(err.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn hashes_known_content() {
        let dir = std::env::temp_dir().join(format!(
            "portyoshka-hash-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let file_path = dir.join("rom.bin");
        let mut file = std::fs::File::create(&file_path).expect("create test file");
        file.write_all(b"portyoshka").expect("write test file");
        drop(file);

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("build runtime");
        let hashes = runtime
            .block_on(hash_file(&file_path))
            .expect("hash test file");
        // `printf portyoshka | md5sum` / `sha1sum`.
        assert_eq!(hashes.md5, "b7aa587e550cf0d2bc91bb134f47db2a");
        assert_eq!(hashes.sha1, "aa78b466a0891baa2900e7f3b67bda72c52c4935");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
