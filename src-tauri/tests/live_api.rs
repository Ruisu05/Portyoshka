//! Live-network checks for the release client, downloader and hasher.
//!
//! These hit the real GitHub/GitLab APIs, so they are `#[ignore]`d by default
//! and run manually before a release:
//!
//! ```sh
//! cargo test --test live_api -- --ignored --nocapture
//! ```
//!
//! They are the Rust equivalent of the old `npm run smoke` network smoke test
//! for the acquisition layer (the install/launch lifecycle still needs a manual
//! pass in the running app).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use portyoshka_lib::models::RepoHost;
use portyoshka_lib::registry;
use portyoshka_lib::services::{downloader, hashes, http};

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("portyoshka-tests")
        .timeout(std::time::Duration::from_secs(120))
        .build()
        .expect("http client")
}

fn unique(name: &str) -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("portyoshka-live-{name}-{}-{n}", std::process::id()))
}

#[tokio::test]
#[ignore = "hits the live GitHub API"]
async fn github_latest_release_parses_and_matches_registry_assets() {
    let release = http::get_latest_release(
        &client(),
        "HarbourMasters/Shipwright",
        None,
        RepoHost::Github,
    )
    .await
    .expect("latest Shipwright release");
    assert!(!release.tag.is_empty(), "tag should not be empty");
    assert!(!release.assets.is_empty(), "assets should not be empty");

    let port = registry::get_port("shipwright").expect("shipwright in registry");
    for pattern in [
        port.asset_pattern.windows.as_deref(),
        port.asset_pattern.linux.as_deref(),
    ] {
        let pattern = pattern.expect("configured asset pattern");
        let matcher = globset::GlobBuilder::new(pattern)
            .literal_separator(true)
            .case_insensitive(true)
            .backslash_escape(true)
            .build()
            .expect("valid asset pattern")
            .compile_matcher();
        assert!(
            release
                .assets
                .iter()
                .any(|asset| matcher.is_match(&asset.name)),
            "no asset matched {pattern}: {:?}",
            release.assets.iter().map(|a| &a.name).collect::<Vec<_>>()
        );
    }
}

#[tokio::test]
#[ignore = "hits the live GitLab API"]
async fn gitlab_latest_release_parses() {
    let release = http::get_latest_release(
        &client(),
        "sonicdcer/ExtremeGRecomp",
        None,
        RepoHost::Gitlab,
    )
    .await
    .expect("latest ExtremeG release");
    assert!(!release.tag.is_empty());
    assert!(
        release
            .assets
            .iter()
            .any(|asset| asset.name.to_lowercase().contains("extremeg")),
        "expected an ExtremeG asset, got {:?}",
        release.assets.iter().map(|a| &a.name).collect::<Vec<_>>()
    );
}

#[tokio::test]
#[ignore = "downloads a real release asset (~2 MB)"]
async fn download_verify_and_hash_a_real_asset() {
    let url = "https://github.com/jqlang/jq/releases/download/jq-1.7.1/jq-windows-amd64.exe";
    let dest = unique("jq.exe.part");
    let progress = Arc::new(AtomicU64::new(0));
    let progress_clone = Arc::clone(&progress);
    downloader::download_to_file(
        &client(),
        url,
        &dest,
        downloader::DownloadOptions {
            expected_size: None,
            digest_sha256: None,
            on_progress: Some(Arc::new(move |downloaded, _| {
                progress_clone.store(downloaded, Ordering::Relaxed);
            })),
            cancel: None,
        },
    )
    .await
    .expect("download jq");

    let meta = std::fs::metadata(&dest).expect("downloaded file");
    assert!(
        meta.len() > 100_000,
        "unexpectedly small download: {}",
        meta.len()
    );
    assert_eq!(progress.load(Ordering::Relaxed), meta.len());

    let digest = hashes::hash_file(&dest).await.expect("hash file");
    assert_eq!(digest.sha1.len(), 40);
    assert_eq!(digest.md5.len(), 32);

    let _ = std::fs::remove_file(&dest);
}
