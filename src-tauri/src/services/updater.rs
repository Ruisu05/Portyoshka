//! Update checks for installed ports and for Portyoshka itself, ported from
//! `src/main/services/updater.ts` on `main`.
//!
//! Neither function returns an error: like the TypeScript implementation, a
//! failure for one repository is embedded in that port's `UpdateCheckResult`
//! so one broken repo never breaks the whole refresh. Latest-release tags are
//! cached for 12 hours in the `settings` table under `lastCheck:<repo>`.

use serde::{Deserialize, Serialize};

use crate::db::now_ms;
use crate::error::AppResult;
use crate::models::{PortConfig, RepoHost, SelfUpdateInfo, UpdateCheckResult};
use crate::registry;
use crate::services::http;
use crate::state::AppState;

/// Portyoshka's own repository (matches `SELF_REPO` in `selfUpdater.ts`).
pub const SELF_REPO: &str = "Ruisu05/Portyoshka";
pub const SELF_RELEASES_URL: &str = "https://github.com/Ruisu05/Portyoshka/releases";

const CACHE_TTL_MS: i64 = 12 * 60 * 60 * 1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct LastCheckCache {
    tag: String,
    at: i64,
}

fn cache_key(repo: &str) -> String {
    format!("lastCheck:{repo}")
}

fn read_cache(state: &AppState, repo: &str) -> Option<LastCheckCache> {
    state.db.get_json::<LastCheckCache>(&cache_key(repo))
}

fn write_cache(state: &AppState, repo: &str, tag: &str) {
    state.db.set_json(
        &cache_key(repo),
        &LastCheckCache {
            tag: tag.to_string(),
            at: now_ms(),
        },
    );
}

fn cache_is_fresh(cache: &LastCheckCache) -> bool {
    now_ms() - cache.at < CACHE_TTL_MS
}

/// Strips one leading `v`/`V`, like `version.replace(/^v/i, '')`.
fn normalize_version(version: &str) -> &str {
    version
        .strip_prefix('v')
        .or_else(|| version.strip_prefix('V'))
        .unwrap_or(version)
}

/// JavaScript `parseInt(segment, 10)` for a version segment: parses the leading
/// integer prefix and returns `None` (JS `NaN`) when there is none.
fn parse_int(segment: &str) -> Option<i64> {
    let text = segment.trim_start();
    let mut end = 0usize;
    let mut has_digits = false;
    for (index, character) in text.char_indices() {
        if index == 0 && (character == '+' || character == '-') {
            end = character.len_utf8();
            continue;
        }
        if character.is_ascii_digit() {
            has_digits = true;
            end = index + character.len_utf8();
        } else {
            break;
        }
    }
    if !has_digits {
        return None;
    }
    text[..end].parse::<i64>().ok()
}

/// Numeric-segment version comparison with the same string fallback as
/// `compareVersions` in `updater.ts`. Returns -1, 0 or 1.
pub fn compare_versions(left: &str, right: &str) -> i32 {
    let left = normalize_version(left);
    let right = normalize_version(right);
    let left_parts: Vec<&str> = left.split('.').collect();
    let right_parts: Vec<&str> = right.split('.').collect();
    let length = left_parts.len().max(right_parts.len());
    for index in 0..length {
        let left_part = left_parts.get(index).copied().unwrap_or("0");
        let right_part = right_parts.get(index).copied().unwrap_or("0");
        match (parse_int(left_part), parse_int(right_part)) {
            (Some(left_number), Some(right_number)) => {
                if left_number < right_number {
                    return -1;
                }
                if left_number > right_number {
                    return 1;
                }
            }
            _ => {
                // One of the segments is not numeric: fall back to comparing
                // the raw segment strings and keep going, like the TS code.
                if left_part < right_part {
                    return -1;
                }
                if left_part > right_part {
                    return 1;
                }
            }
        }
    }
    0
}

async fn latest_tag(
    state: &AppState,
    repo: &str,
    repo_host: RepoHost,
    token: Option<&str>,
    force: bool,
) -> AppResult<String> {
    if !force {
        if let Some(cache) = read_cache(state, repo) {
            if cache_is_fresh(&cache) {
                return Ok(cache.tag);
            }
        }
    }
    let release = http::get_latest_release(&state.http, repo, token, repo_host).await?;
    write_cache(state, repo, &release.tag);
    Ok(release.tag)
}

async fn check_one(
    state: &AppState,
    port: &PortConfig,
    token: Option<&str>,
    force: bool,
) -> AppResult<UpdateCheckResult> {
    let installed = state.db.get_installed(&port.id);
    let latest = latest_tag(
        state,
        &port.repo,
        port.repo_host.unwrap_or(RepoHost::Github),
        token,
        force,
    )
    .await?;
    let has_update = installed
        .as_ref()
        .is_some_and(|installed| compare_versions(&latest, &installed.version) > 0);
    Ok(UpdateCheckResult {
        port_id: port.id.clone(),
        installed_version: installed.map(|installed| installed.version),
        latest_version: latest,
        has_update,
        error: None,
    })
}

/// Checks every visible port for a newer release. Per-port failures are
/// reported inside the result (like the Electron implementation) so one bad
/// repository never fails the whole refresh. Uses a 12 hour cache unless
/// `force` is set.
///
/// The requests run in small chunks: a cold cache otherwise means 28 sequential
/// network calls (up to ~40 s), which made the very first library render look
/// empty. Results keep the registry order.
pub async fn check_for_updates(state: &AppState, force: bool) -> Vec<UpdateCheckResult> {
    const CHECK_CONCURRENCY: usize = 6;

    let token = state.github_token();
    let ports = registry::visible_ports_on(state.platform);
    let mut results = Vec::with_capacity(ports.len());
    for (chunk_index, chunk) in ports.chunks(CHECK_CONCURRENCY).enumerate() {
        let outcomes =
            futures_util::future::join_all(chunk.iter().enumerate().map(|(offset, port)| {
                let token = token.clone();
                let index = chunk_index * CHECK_CONCURRENCY + offset;
                let port: &'static PortConfig = port;
                async move {
                    let result = match check_one(state, port, token.as_deref(), force).await {
                        Ok(result) => result,
                        Err(err) => UpdateCheckResult {
                            port_id: port.id.clone(),
                            installed_version: None,
                            latest_version: String::new(),
                            has_update: false,
                            error: Some(err.info()),
                        },
                    };
                    (index, result)
                }
            }))
            .await;
        results.extend(outcomes);
    }
    results.sort_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Checks Portyoshka's own releases (SELF_REPO) for a newer version.
pub async fn check_for_self_update(state: &AppState, force: bool) -> SelfUpdateInfo {
    let current_version = env!("CARGO_PKG_VERSION").to_string();
    let token = state.github_token();
    match latest_tag(state, SELF_REPO, RepoHost::Github, token.as_deref(), force).await {
        Ok(latest) => SelfUpdateInfo {
            current_version: current_version.clone(),
            has_update: compare_versions(&latest, &current_version) > 0,
            latest_version: latest,
            error: None,
        },
        Err(err) => SelfUpdateInfo {
            current_version,
            latest_version: String::new(),
            has_update: false,
            error: Some(err.info()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{compare_versions, normalize_version, parse_int};

    #[test]
    fn normalizes_leading_v() {
        assert_eq!(normalize_version("v1.2.3"), "1.2.3");
        assert_eq!(normalize_version("V1.2.3"), "1.2.3");
        assert_eq!(normalize_version("1.2.3"), "1.2.3");
        assert_eq!(normalize_version("vv1"), "v1");
    }

    #[test]
    fn parses_integer_prefixes_like_js_parse_int() {
        assert_eq!(parse_int("12"), Some(12));
        assert_eq!(parse_int("12-beta"), Some(12));
        assert_eq!(parse_int("+3"), Some(3));
        assert_eq!(parse_int("-2"), Some(-2));
        assert_eq!(parse_int("beta"), None);
        assert_eq!(parse_int(""), None);
        assert_eq!(parse_int(" 7"), Some(7));
    }

    #[test]
    fn compares_numeric_segments() {
        assert_eq!(compare_versions("1.2.3", "1.2.3"), 0);
        assert_eq!(compare_versions("v1.2.3", "1.2.4"), -1);
        assert_eq!(compare_versions("1.2.10", "1.2.9"), 1);
        assert_eq!(compare_versions("2.0", "2.0.0"), 0);
        assert_eq!(compare_versions("1.3.8", "v1.10.0"), -1);
        assert_eq!(compare_versions("1.10.0", "1.3.8"), 1);
    }

    #[test]
    fn falls_back_to_string_segments() {
        // Same shape as `ci-dev-build` style rolling tags: non-numeric
        // segments are compared as strings when either side is NaN.
        assert_eq!(compare_versions("ci-dev-build", "ci-dev-build"), 0);
        assert!(compare_versions("ci-dev-build2", "ci-dev-build10") > 0);
        // A numeric segment versus a non-numeric one uses the string compare.
        assert!(compare_versions("1.beta", "1.2") > 0);
    }
}
