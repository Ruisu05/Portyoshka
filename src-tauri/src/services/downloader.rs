//! Streaming asset downloader. Ported from `src/main/services/downloader.ts`:
//! writes to `{dest}.part`, verifies the expected size and optional SHA-256
//! digest, then renames into place. Any failure removes the partial file.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use tokio_util::sync::CancellationToken;

use crate::error::{AppError, AppResult, ErrorCode};

/// Progress callback: `(downloaded_bytes, total_bytes)`.
pub type ProgressFn = Arc<dyn Fn(u64, u64) + Send + Sync>;

#[derive(Default, Clone)]
pub struct DownloadOptions {
    pub expected_size: Option<u64>,
    /// GitHub asset digest, e.g. `sha256:abc...`; verified when present.
    pub digest_sha256: Option<String>,
    pub on_progress: Option<ProgressFn>,
    pub cancel: Option<CancellationToken>,
}

/// Downloads can legitimately take a long time; the shared HTTP client has a
/// short total timeout, so each download request overrides it and relies on
/// the cancellation token instead.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(6 * 60 * 60);

fn cancelled() -> AppError {
    AppError::new(ErrorCode::Cancelled, "Download cancelled")
}

fn disk_full() -> AppError {
    AppError::new(
        ErrorCode::DiskFull,
        "Not enough disk space to finish the download",
    )
}

fn download_failed(detail: impl Into<String>) -> AppError {
    AppError::new(ErrorCode::DownloadFailed, "Download failed").with_detail(detail)
}

fn is_disk_full(err: &std::io::Error) -> bool {
    // ENOSPC, ERROR_DISK_FULL (112) and ERROR_HANDLE_DISK_FULL (39).
    matches!(err.raw_os_error(), Some(28) | Some(39) | Some(112))
}

fn io_failure(err: std::io::Error) -> AppError {
    if is_disk_full(&err) {
        disk_full()
    } else {
        download_failed(err.to_string())
    }
}

fn with_part_suffix(dest: &Path) -> PathBuf {
    let mut part = dest.as_os_str().to_os_string();
    part.push(".part");
    PathBuf::from(part)
}

fn strip_sha256_prefix(digest: &str) -> &str {
    match digest.get(..7) {
        Some(prefix) if prefix.eq_ignore_ascii_case("sha256:") => &digest[7..],
        _ => digest,
    }
}

/// Streams a URL to `dest` (`dest.part` then rename), verifying size and
/// optional SHA-256 digest.
pub async fn download_to_file(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    options: DownloadOptions,
) -> AppResult<()> {
    let part_path = with_part_suffix(dest);
    let result = download_inner(client, url, dest, &part_path, &options).await;
    if result.is_err() {
        let _ = tokio::fs::remove_file(&part_path).await;
    }
    result
}

async fn download_inner(
    client: &reqwest::Client,
    url: &str,
    dest: &Path,
    part_path: &Path,
    options: &DownloadOptions,
) -> AppResult<()> {
    let cancel = options.cancel.clone();
    let request = client
        .get(url)
        .header("User-Agent", "portyoshka")
        .timeout(DOWNLOAD_TIMEOUT);

    let response = match &cancel {
        Some(token) => tokio::select! {
            _ = token.cancelled() => return Err(cancelled()),
            result = request.send() => result,
        },
        None => request.send().await,
    }
    .map_err(|err| {
        if cancel.as_ref().is_some_and(|token| token.is_cancelled()) {
            cancelled()
        } else {
            AppError::new(
                ErrorCode::NetworkOffline,
                "Download failed. Check your network connection.",
            )
            .with_detail(err.to_string())
        }
    })?;

    if !response.status().is_success() {
        return Err(AppError::new(
            ErrorCode::DownloadFailed,
            format!("Download failed (HTTP {})", response.status().as_u16()),
        ));
    }

    let content_length = response.content_length().unwrap_or(0);
    let total_bytes = match options.expected_size {
        Some(size) if size > 0 => size,
        _ => content_length,
    };

    if let Some(parent) = part_path.parent() {
        if !parent.as_os_str().is_empty() {
            tokio::fs::create_dir_all(parent)
                .await
                .map_err(io_failure)?;
        }
    }

    let mut file = tokio::fs::File::create(part_path)
        .await
        .map_err(io_failure)?;
    let mut hasher = options.digest_sha256.as_ref().map(|_| Sha256::new());
    let mut downloaded: u64 = 0;
    let mut stream = response.bytes_stream();

    loop {
        let next = match &cancel {
            Some(token) => tokio::select! {
                _ = token.cancelled() => return Err(cancelled()),
                chunk = stream.next() => chunk,
            },
            None => stream.next().await,
        };
        let Some(chunk) = next else { break };
        let chunk = chunk.map_err(|err| {
            if cancel.as_ref().is_some_and(|token| token.is_cancelled()) {
                cancelled()
            } else {
                download_failed(err.to_string())
            }
        })?;

        if let Some(hasher) = hasher.as_mut() {
            hasher.update(&chunk);
        }
        downloaded += chunk.len() as u64;
        if let Some(on_progress) = options.on_progress.as_ref() {
            on_progress(downloaded, total_bytes);
        }
        file.write_all(&chunk).await.map_err(io_failure)?;
    }

    file.flush().await.map_err(io_failure)?;
    drop(file);

    if cancel.as_ref().is_some_and(|token| token.is_cancelled()) {
        return Err(cancelled());
    }

    if let Some(expected) = options.expected_size {
        if expected > 0 && downloaded != expected {
            return Err(AppError::new(
                ErrorCode::DownloadIncomplete,
                format!("Downloaded {downloaded} of {expected} bytes. The download was cut short."),
            ));
        }
    }

    if let (Some(expected_digest), Some(hasher)) = (options.digest_sha256.as_ref(), hasher) {
        let expected_hex = strip_sha256_prefix(expected_digest).to_ascii_lowercase();
        let actual_hex = hex::encode(hasher.finalize());
        if actual_hex != expected_hex {
            return Err(AppError::new(
                ErrorCode::ChecksumMismatch,
                "The downloaded file failed its checksum verification and was discarded.",
            )
            .with_detail(format!("expected {expected_hex}, got {actual_hex}")));
        }
    }

    // Node's `rename` replaces an existing destination; `rename(2)` does too on
    // Unix, while Windows refuses, so remove any stale file first.
    let _ = tokio::fs::remove_file(dest).await;
    tokio::fs::rename(part_path, dest)
        .await
        .map_err(io_failure)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU32, Ordering};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    static COUNTER: AtomicU32 = AtomicU32::new(0);

    struct TempFile {
        dir: PathBuf,
        dest: PathBuf,
    }

    impl TempFile {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "portyoshka-download-test-{tag}-{}-{}",
                std::process::id(),
                COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir_all(&dir).expect("create temp dir");
            let dest = dir.join("nested").join("asset.bin");
            Self { dir, dest }
        }

        fn dest(&self) -> &Path {
            &self.dest
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// Serves a single HTTP/1.1 response on the listener, then closes.
    async fn serve_once(listener: TcpListener, status: &'static str, body: Vec<u8>) {
        let (mut socket, _) = listener.accept().await.expect("accept test connection");
        let mut buffer = [0u8; 1024];
        let mut request = Vec::new();
        loop {
            let read = socket.read(&mut buffer).await.unwrap_or(0);
            if read == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..read]);
            if request.windows(4).any(|window| window == b"\r\n\r\n") {
                break;
            }
        }
        let head = format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let _ = socket.write_all(head.as_bytes()).await;
        let _ = socket.write_all(&body).await;
        let _ = socket.shutdown().await;
    }

    /// Returns a `http://` URL whose server answers with `status` and `body`.
    async fn start_server(status: &'static str, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let addr = listener.local_addr().expect("read test server address");
        let _server = tokio::spawn(serve_once(listener, status, body));
        format!("http://{addr}/asset.bin")
    }

    fn sha256_hex(data: &[u8]) -> String {
        hex::encode(Sha256::digest(data))
    }

    #[tokio::test]
    async fn downloads_and_verifies_digest() {
        let body = b"portyoshka download payload".to_vec();
        let url = start_server("200 OK", body.clone()).await;
        let client = reqwest::Client::new();
        let temp = TempFile::new("success");
        let calls = Arc::new(std::sync::Mutex::new(Vec::<(u64, u64)>::new()));
        let calls_in_callback = Arc::clone(&calls);
        let on_progress: ProgressFn = Arc::new(move |downloaded, total| {
            calls_in_callback
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .push((downloaded, total));
        });

        download_to_file(
            &client,
            &url,
            temp.dest(),
            DownloadOptions {
                expected_size: Some(body.len() as u64),
                digest_sha256: Some(format!("sha256:{}", sha256_hex(&body))),
                on_progress: Some(on_progress),
                cancel: None,
            },
        )
        .await
        .expect("download should succeed");

        assert_eq!(
            std::fs::read(temp.dest()).expect("read downloaded file"),
            body
        );
        assert!(!with_part_suffix(temp.dest()).exists());
        let calls = calls.lock().unwrap_or_else(|err| err.into_inner());
        assert_eq!(
            calls.last().copied(),
            Some((body.len() as u64, body.len() as u64))
        );
    }

    #[tokio::test]
    async fn reports_incomplete_downloads() {
        let url = start_server("200 OK", vec![1, 2, 3, 4, 5]).await;
        let client = reqwest::Client::new();
        let temp = TempFile::new("incomplete");

        let err = download_to_file(
            &client,
            &url,
            temp.dest(),
            DownloadOptions {
                expected_size: Some(10),
                ..DownloadOptions::default()
            },
        )
        .await
        .expect_err("short body must be reported");
        assert_eq!(err.code(), ErrorCode::DownloadIncomplete);
        assert!(err.to_string().contains("Downloaded 5 of 10 bytes"));
        assert!(!temp.dest().exists());
        assert!(!with_part_suffix(temp.dest()).exists());
    }

    #[tokio::test]
    async fn rejects_checksum_mismatches() {
        let body = b"checksum payload".to_vec();
        let url = start_server("200 OK", body.clone()).await;
        let client = reqwest::Client::new();
        let temp = TempFile::new("checksum");
        let wrong_digest = sha256_hex(b"something else");

        let err = download_to_file(
            &client,
            &url,
            temp.dest(),
            DownloadOptions {
                expected_size: Some(body.len() as u64),
                digest_sha256: Some(wrong_digest.clone()),
                ..DownloadOptions::default()
            },
        )
        .await
        .expect_err("digest mismatch must fail");
        assert_eq!(err.code(), ErrorCode::ChecksumMismatch);
        assert!(err.to_string().contains("failed its checksum verification"));
        assert!(!temp.dest().exists());
        assert!(!with_part_suffix(temp.dest()).exists());
    }

    #[tokio::test]
    async fn reports_http_failures() {
        let url = start_server("404 Not Found", Vec::new()).await;
        let client = reqwest::Client::new();
        let temp = TempFile::new("http");

        let err = download_to_file(&client, &url, temp.dest(), DownloadOptions::default())
            .await
            .expect_err("404 must fail");
        assert_eq!(err.code(), ErrorCode::DownloadFailed);
        assert!(err.to_string().contains("HTTP 404"));
        assert!(!with_part_suffix(temp.dest()).exists());
    }

    #[tokio::test]
    async fn honours_a_pre_cancelled_token() {
        // A server that accepts and then never answers forces the download to
        // wait, so only the cancellation branch can complete.
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind test server");
        let addr = listener.local_addr().expect("read test server address");
        let _server = tokio::spawn(async move {
            let (_socket, _) = listener.accept().await.expect("accept");
            std::future::pending::<()>().await;
        });
        let url = format!("http://{addr}/asset.bin");
        let client = reqwest::Client::new();
        let temp = TempFile::new("cancelled");
        let token = CancellationToken::new();
        token.cancel();

        let err = download_to_file(
            &client,
            &url,
            temp.dest(),
            DownloadOptions {
                cancel: Some(token),
                ..DownloadOptions::default()
            },
        )
        .await
        .expect_err("cancelled download must fail");
        assert_eq!(err.code(), ErrorCode::Cancelled);
        assert!(!with_part_suffix(temp.dest()).exists());
    }

    #[test]
    fn part_path_appends_suffix() {
        let path = with_part_suffix(Path::new("C:/tmp/game.zip"));
        assert_eq!(path, PathBuf::from("C:/tmp/game.zip.part"));
    }

    #[test]
    fn strips_optional_sha256_prefix_case_insensitively() {
        assert_eq!(strip_sha256_prefix("sha256:abcd"), "abcd");
        assert_eq!(strip_sha256_prefix("SHA256:abcd"), "abcd");
        assert_eq!(strip_sha256_prefix("abcd"), "abcd");
        // Short/non-ASCII values must not panic.
        assert_eq!(strip_sha256_prefix("sha"), "sha");
        assert_eq!(strip_sha256_prefix(""), "");
        assert_eq!(strip_sha256_prefix("sha256:é"), "é");
    }
}
