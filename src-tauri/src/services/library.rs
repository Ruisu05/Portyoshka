//! Library and catalog views, ported from `src/main/services/library.ts` on
//! `main`. The renderer gets the same `LibraryEntry` shape from these builds.

use std::collections::HashSet;

use crate::error::AppResult;
use crate::models::{LibraryEntry, PortConfig, UpdateCheckResult};
use crate::registry;
use crate::services::rom_library;
use crate::services::steam;
use crate::state::AppState;

/// Builds the full library view: every port visible on this platform with its
/// install/ROM/playtime/Steam state.
pub fn build_library(
    state: &AppState,
    update_results: &[UpdateCheckResult],
) -> AppResult<Vec<LibraryEntry>> {
    let update_by_port: std::collections::HashMap<&str, &UpdateCheckResult> = update_results
        .iter()
        .map(|result| (result.port_id.as_str(), result))
        .collect();
    let steam_ids = steam::list_shortcut_app_ids(state.platform, &state.home_dir);

    let mut entries = Vec::new();
    for port in registry::visible_ports_on(state.platform) {
        let installed = state.db.get_installed(&port.id);
        let update = update_by_port.get(port.id.as_str());
        let playtime = state.db.get_playtime(&port.id);

        let in_steam = installed.as_ref().is_some_and(|installed| {
            let app_id =
                steam::steam_shortcut_app_id(&installed.executable_path, &port.display_name);
            steam_ids.contains(&app_id)
        });

        entries.push(LibraryEntry {
            port: (*port).clone(),
            installed,
            update_available: update.is_some_and(|result| result.has_update),
            latest_version: update.and_then(|result| {
                if result.error.is_none() {
                    Some(result.latest_version.clone())
                } else {
                    None
                }
            }),
            rom_status: rom_library::get_rom_status(state, port),
            running: state.launch.is_running(&port.id),
            playtime_ms: playtime.total_ms,
            last_played_at: playtime.last_played_at,
            in_steam,
        });
    }
    Ok(entries)
}

/// Ports that can still be installed (not already installed), used by the
/// "browse other ports" catalog view.
pub fn build_catalog(state: &AppState) -> AppResult<Vec<PortConfig>> {
    let installed_ids: HashSet<String> = state
        .db
        .list_installed()
        .into_iter()
        .map(|port| port.id)
        .collect();
    Ok(registry::visible_ports_on(state.platform)
        .into_iter()
        .filter(|port| !installed_ids.contains(&port.id))
        .map(|port| (*port).clone())
        .collect())
}
