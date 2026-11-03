//! Release metadata for GitHub and GitLab ports. Ported from
//! `src/main/services/github.ts`; behaviour, error codes and messages match.

use std::time::Duration;

use serde::Deserialize;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::models::{ReleaseAsset, ReleaseInfo, RepoHost};

const GITHUB_API_ROOT: &str = "https://api.github.com";
const GITLAB_API_ROOT: &str = "https://gitlab.com/api/v4";
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Deserialize)]
struct GithubReleaseBody {
    tag_name: Option<String>,
    name: Option<String>,
    published_at: Option<String>,
    assets: Option<Vec<GithubAssetBody>>,
}

#[derive(Debug, Deserialize)]
struct GithubAssetBody {
    name: Option<String>,
    browser_download_url: Option<String>,
    size: Option<u64>,
    digest: Option<String>,
    content_type: Option<String>,
}

#[derive(Debug, Deserialize)]
struct GitlabReleaseBody {
    tag_name: Option<String>,
    name: Option<String>,
    released_at: Option<String>,
    assets: Option<GitlabAssetsBody>,
}

#[derive(Debug, Deserialize)]
struct GitlabAssetsBody {
    links: Option<Vec<GitlabLinkBody>>,
}

#[derive(Debug, Deserialize)]
struct GitlabLinkBody {
    name: Option<String>,
    url: Option<String>,
    direct_asset_url: Option<String>,
    link_type: Option<String>,
}

/// `encodeURIComponent` equivalent: encodes everything except the unreserved
/// characters JavaScript leaves alone. `repo` is normally `"owner/name"`, so
/// the `/` must become `%2F` for the GitLab project path.
fn encode_uri_component(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len() * 3);
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => encoded.push(byte as char),
            _ => {
                use std::fmt::Write as _;
                let _ = write!(encoded, "%{byte:02X}");
            }
        }
    }
    encoded
}

/// Performs one API request and returns `(status, body_text)`. Mirrors the
/// Electron `fetchJson` helper: rate limiting and API/network failures are
/// translated here, while a 404 is returned to the caller to interpret.
async fn fetch_json(
    client: &reqwest::Client,
    url: &str,
    token: Option<&str>,
) -> AppResult<(u16, String)> {
    let mut request = client
        .get(url)
        .timeout(DEFAULT_TIMEOUT)
        .header("Accept", "application/json")
        .header("User-Agent", "portyoshka");
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }

    let response = match request.send().await {
        Ok(response) => response,
        Err(err) => {
            if err.is_timeout() {
                return Err(AppError::new(
                    ErrorCode::NetworkOffline,
                    format!("The request to the release host timed out ({url})"),
                ));
            }
            return Err(AppError::new(
                ErrorCode::NetworkOffline,
                "Cannot reach the release host. Check your network connection.",
            ));
        }
    };

    let status = response.status().as_u16();
    if status == 403 || status == 429 {
        let mut error = AppError::new(
            ErrorCode::RateLimited,
            "The release API rate limit was reached.",
        );
        if token.is_none() {
            error = error
                .with_detail("Try adding a personal access token in Settings, or wait a while.");
        }
        return Err(error);
    }
    if !response.status().is_success() && status != 404 {
        return Err(AppError::new(
            ErrorCode::ApiError,
            format!("Release API error (HTTP {status}) for {url}"),
        ));
    }

    // A body that cannot be read/decoded is treated like the TS `null` body.
    let body = response.text().await.unwrap_or_default();
    Ok((status, body))
}

fn unexpected_github_response(repo: &str) -> AppError {
    AppError::new(
        ErrorCode::ApiError,
        format!("Unexpected GitHub API response for {repo}"),
    )
}

fn github_body_to_release(body: Option<GithubReleaseBody>, repo: &str) -> AppResult<ReleaseInfo> {
    let body = body.ok_or_else(|| unexpected_github_response(repo))?;
    let tag = body
        .tag_name
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| unexpected_github_response(repo))?;
    let name = body.name.unwrap_or_else(|| tag.clone());
    let published_at = body.published_at.unwrap_or_default();
    let assets = body
        .assets
        .unwrap_or_default()
        .into_iter()
        .filter_map(|asset| {
            let name = asset.name?;
            let browser_download_url = asset.browser_download_url?;
            Some(ReleaseAsset {
                name,
                browser_download_url,
                size: asset.size.unwrap_or(0),
                digest: asset.digest,
                content_type: asset.content_type,
            })
        })
        .collect();
    Ok(ReleaseInfo {
        tag,
        name,
        published_at,
        assets,
    })
}

async fn get_latest_github_release(
    client: &reqwest::Client,
    repo: &str,
    token: Option<&str>,
) -> AppResult<ReleaseInfo> {
    let latest_url = format!("{GITHUB_API_ROOT}/repos/{repo}/releases/latest");
    let (status, body) = fetch_json(client, &latest_url, token).await?;
    if status != 404 {
        let parsed = serde_json::from_str::<GithubReleaseBody>(&body).ok();
        return github_body_to_release(parsed, repo);
    }

    // No stable release: fall back to the newest release of any kind
    // (prereleases included), which GitHub returns first.
    let list_url = format!("{GITHUB_API_ROOT}/repos/{repo}/releases?per_page=5");
    let (_, body) = fetch_json(client, &list_url, token).await?;
    let releases = serde_json::from_str::<Vec<GithubReleaseBody>>(&body).unwrap_or_default();
    let mut releases = releases.into_iter();
    let newest = releases.next().ok_or_else(|| {
        AppError::new(
            ErrorCode::NoRelease,
            format!("No releases found for {repo}"),
        )
    })?;
    github_body_to_release(Some(newest), repo)
}

fn unexpected_gitlab_response(repo: &str) -> AppError {
    AppError::new(
        ErrorCode::ApiError,
        format!("Unexpected GitLab API response for {repo}"),
    )
}

fn gitlab_body_to_release(body: Option<GitlabReleaseBody>, repo: &str) -> AppResult<ReleaseInfo> {
    let release = body.ok_or_else(|| unexpected_gitlab_response(repo))?;
    let tag = release
        .tag_name
        .filter(|tag| !tag.is_empty())
        .ok_or_else(|| unexpected_gitlab_response(repo))?;
    let name = release.name.unwrap_or_else(|| tag.clone());
    let published_at = release.released_at.unwrap_or_default();

    let mut assets = Vec::new();
    let links = release
        .assets
        .and_then(|assets| assets.links)
        .unwrap_or_default();
    for link in links {
        if link.link_type.as_deref() != Some("package") {
            continue;
        }
        let Some(name) = link.name else { continue };
        let Some(url) = link.direct_asset_url.or(link.url) else {
            continue;
        };
        assets.push(ReleaseAsset {
            name,
            browser_download_url: url,
            size: 0,
            digest: None,
            content_type: None,
        });
    }

    Ok(ReleaseInfo {
        tag,
        name,
        published_at,
        assets,
    })
}

async fn get_latest_gitlab_release(client: &reqwest::Client, repo: &str) -> AppResult<ReleaseInfo> {
    let encoded = encode_uri_component(repo);
    let url = format!("{GITLAB_API_ROOT}/projects/{encoded}/releases/permalink/latest");
    let (status, body) = fetch_json(client, &url, None).await?;
    if status == 404 {
        return Err(AppError::new(
            ErrorCode::NoRelease,
            format!("No releases found for {repo}"),
        ));
    }
    let parsed = serde_json::from_str::<GitlabReleaseBody>(&body).ok();
    gitlab_body_to_release(parsed, repo)
}

/// Fetches the latest release for a GitHub or GitLab repository. GitHub falls
/// back to the newest release (prereleases included) when no stable release
/// exists, matching the Electron implementation.
pub async fn get_latest_release(
    client: &reqwest::Client,
    repo: &str,
    token: Option<&str>,
    host: RepoHost,
) -> AppResult<ReleaseInfo> {
    match host {
        RepoHost::Gitlab => get_latest_gitlab_release(client, repo).await,
        RepoHost::Github => get_latest_github_release(client, repo, token).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_gitlab_project_paths() {
        assert_eq!(encode_uri_component("owner/repo"), "owner%2Frepo");
        assert_eq!(encode_uri_component("a b"), "a%20b");
        assert_eq!(encode_uri_component("Some_User.name-1"), "Some_User.name-1");
        assert_eq!(encode_uri_component("100%/x"), "100%25%2Fx");
    }

    #[test]
    fn maps_github_release_bodies() {
        let body = serde_json::from_str::<GithubReleaseBody>(
            r#"{
                "tag_name": "v1.2.3",
                "name": null,
                "published_at": "2024-05-01T12:00:00Z",
                "assets": [
                    {
                        "name": "Game-win64.zip",
                        "browser_download_url": "https://example.com/Game-win64.zip",
                        "size": 42,
                        "digest": "sha256:deadbeef",
                        "content_type": "application/zip"
                    },
                    { "name": "no-download-url.zip" },
                    { "browser_download_url": "https://example.com/no-name.zip" }
                ]
            }"#,
        )
        .expect("parse GitHub release JSON");
        let release = github_body_to_release(Some(body), "owner/repo").expect("map release");
        assert_eq!(release.tag, "v1.2.3");
        assert_eq!(release.name, "v1.2.3");
        assert_eq!(release.published_at, "2024-05-01T12:00:00Z");
        assert_eq!(release.assets.len(), 1);
        let asset = &release.assets[0];
        assert_eq!(asset.name, "Game-win64.zip");
        assert_eq!(
            asset.browser_download_url,
            "https://example.com/Game-win64.zip"
        );
        assert_eq!(asset.size, 42);
        assert_eq!(asset.digest.as_deref(), Some("sha256:deadbeef"));
        assert_eq!(asset.content_type.as_deref(), Some("application/zip"));

        // A body without a tag keeps the Electron API_ERROR.
        let no_tag =
            serde_json::from_str::<GithubReleaseBody>("{}").expect("parse empty GitHub body");
        let err = github_body_to_release(Some(no_tag), "owner/repo").expect_err("tag required");
        assert_eq!(err.code(), ErrorCode::ApiError);
        assert!(err.to_string().contains("Unexpected GitHub API response"));

        let missing = github_body_to_release(None, "owner/repo").expect_err("body required");
        assert_eq!(missing.code(), ErrorCode::ApiError);
    }

    #[test]
    fn maps_gitlab_release_bodies() {
        let body = serde_json::from_str::<GitlabReleaseBody>(
            r#"{
                "tag_name": "v2.0.0",
                "name": "Release 2",
                "released_at": "2024-06-02T08:30:00Z",
                "assets": {
                    "links": [
                        {
                            "name": "Game-linux.tar.gz",
                            "url": "https://gitlab.com/owner/repo/-/releases/v2.0.0/downloads/Game-linux.tar.gz",
                            "direct_asset_url": "https://gitlab.com/direct/Game-linux.tar.gz",
                            "link_type": "package"
                        },
                        {
                            "name": "Release notes",
                            "url": "https://gitlab.com/owner/repo/-/releases/v2.0.0",
                            "link_type": "other"
                        },
                        {
                            "name": "Only-url",
                            "url": "https://gitlab.com/only-url.tar.gz",
                            "link_type": "package"
                        }
                    ]
                }
            }"#,
        )
        .expect("parse GitLab release JSON");
        let release = gitlab_body_to_release(Some(body), "owner/repo").expect("map release");
        assert_eq!(release.tag, "v2.0.0");
        assert_eq!(release.name, "Release 2");
        assert_eq!(release.published_at, "2024-06-02T08:30:00Z");
        // Non-package links are ignored; direct_asset_url wins over url.
        assert_eq!(release.assets.len(), 2);
        assert_eq!(
            release.assets[0].browser_download_url,
            "https://gitlab.com/direct/Game-linux.tar.gz"
        );
        assert_eq!(
            release.assets[1].browser_download_url,
            "https://gitlab.com/only-url.tar.gz"
        );
        assert_eq!(release.assets[0].size, 0);

        let no_tag =
            serde_json::from_str::<GitlabReleaseBody>("{}").expect("parse empty GitLab body");
        let err = gitlab_body_to_release(Some(no_tag), "owner/repo").expect_err("tag required");
        assert_eq!(err.code(), ErrorCode::ApiError);
        assert!(err.to_string().contains("Unexpected GitLab API response"));
    }
}
