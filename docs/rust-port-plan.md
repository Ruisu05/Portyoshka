# Portyoshka → Rust/Tauri port plan

The Rust/Tauri port is complete and merged into `main` (2026-11-03, release 1.5).
The Electron/TypeScript implementation it replaced remains in git history up to
commit `ac0b4d2` (release 1.3.8), which is the reference for every behaviour
described here.

## Architecture decision

**Tauri 2 shell + Rust core + the existing React renderer.**

- The entire app backend (registry, SQLite, GitHub/GitLab API, downloader,
  extraction, installer, launcher, mods, Steam shortcuts, self-update, settings)
  is re-implemented in Rust under `src-tauri/src/`.
- The renderer stays React/TypeScript/CSS byte-for-byte where possible. The
  Electron preload bridge is replaced by `src/renderer/portyoshka.ts`, which
  exposes the exact same `window.portyoshka` object shape on top of Tauri
  `invoke`/`listen`. That keeps every component and the Zustand store unchanged.
- Why not a pure-Rust GUI (egui/iced): the app's value is its polished CSS UI
  (28 KB of hand-tuned CSS, vendored fonts, per-port artwork). Rewriting it in
  an immediate-mode toolkit would be a much larger, lower-fidelity project.
  Tauri gives us the Rust core *and* removes Electron/Node from the runtime.

Data compatibility: the SQLite schema and the user-data directory
(`%APPDATA%/Portyoshka`, `~/.config/Portyoshka`,
`~/Library/Application Support/Portyoshka`) match the Electron build, so an
existing library keeps working.

## Layout and ownership

Lead-owned (do **not** edit these unless the Lead asks):

```
package.json, tsconfig.json, vite.config.ts, index.html, .eslintrc.json
src/shared/types.ts                 (IPC data contract, unchanged)
src-tauri/Cargo.toml                (dependency changes go through the Lead)
src-tauri/build.rs, tauri.conf.json, capabilities/
src-tauri/src/{main,lib}.rs
src-tauri/src/{models,error,paths,db,state,install_queue,registry}.rs
src-tauri/src/services/{mod,settings,dialogs,launcher,installer,...}.rs  ← only stubs initially; see owner table
src-tauri/src/commands/mod.rs
src-tauri/src/commands/core.rs
docs/, README.md, CHANGELOG.md, .github/
```

Owner table (write scope = these exact files):

| Stream | Owner | Files |
| --- | --- | --- |
| registry | `registry` | `src-tauri/src/registry.rs` |
| net | `net` | `services/http.rs`, `services/downloader.rs`, `services/hashes.rs`, `services/extractor.rs` |
| lifecycle | `lifecycle` | `services/installer.rs`, `services/uninstall.rs`, `services/library.rs`, `services/rom_library.rs`, `services/updater.rs`, `services/user_files.rs`, `commands/install.rs` |
| launcher | `launcher` | `services/launcher.rs`, `commands/launch.rs` |
| extras | `extras` | `services/mods.rs`, `services/steam.rs`, `services/binvdf.rs`, `services/self_update.rs`, `commands/mods.rs` |
| frontend | `frontend` | `src/renderer/**` (new `portyoshka.ts`, edits to `main.tsx`, `PortCard.tsx`, others only if required) |

Everyone: no `git` commands, no file outside your write scope, no Cargo.toml
edits. Shared module interfaces below are frozen — if a signature is wrong,
message the Lead instead of changing it in someone else's file.

Reference implementation (read from the original checkout, **not** in this
worktree): `C:\Users\L_J\Documents\Projects\Portyoshka\src\...`
- `src/main/services/*.ts` — behaviour to port
- `src/main/registry/ports/*.ts` — port configs
- `src/shared/types.ts` — IPC contract (same file here)
- `src/renderer/**` + `src/preload.ts` — frontend/bridge reference

## Build commands (Windows, from worktree root)

- Rust type-check: `cargo check` (from `src-tauri/`; first run is slow)
- Rust tests: `cargo test` (from `src-tauri/`)
- Frontend type-check: `npx tsc --noEmit`
- Frontend build: `npx vite build`
- Full app: `npm run dev` (Tauri dev; needs a webview — do not run it while
  another agent is using the machine for builds unless coordinating)
- Lint: `npm run lint`

Rust warnings are not errors, but avoid new ones. `cargo fmt` will be run once
at integration; do not reformat unrelated files.

## Frozen module interfaces

```rust
// registry.rs
pub fn ports() -> &'static [PortConfig]
pub fn get_port(id: &str) -> Option<&'static PortConfig>
pub fn is_supported_on_platform(port: &PortConfig, platform: Platform) -> bool
pub fn visible_ports_on(platform: Platform) -> Vec<&'static PortConfig>

// services/http.rs
pub async fn get_latest_release(
    client: &reqwest::Client, repo: &str, token: Option<&str>, host: RepoHost,
) -> AppResult<ReleaseInfo>

// services/downloader.rs
pub type ProgressFn = Arc<dyn Fn(u64, u64) + Send + Sync>;
pub struct DownloadOptions {
    pub expected_size: Option<u64>,
    pub digest_sha256: Option<String>,
    pub on_progress: Option<ProgressFn>,
    pub cancel: Option<CancellationToken>,
}
pub async fn download_to_file(
    client: &reqwest::Client, url: &str, dest: &Path, options: DownloadOptions,
) -> AppResult<()>

// services/hashes.rs
pub struct FileHashes { pub md5: String, pub sha1: String }
pub async fn hash_file(path: &Path) -> AppResult<FileHashes>

// services/extractor.rs
pub enum ArchiveKind { Zip, TarGz, Unsupported }
pub fn detect_archive_kind(file_name: &str) -> ArchiveKind
pub fn detect_archive_kind_by_content(path: &Path) -> ArchiveKind
pub async fn extract_zip(archive: &Path, dest: &Path, on_progress: Option<ProgressFn>) -> AppResult<()>
pub async fn extract_tar_gz(archive: &Path, dest: &Path, on_progress: Option<ProgressFn>) -> AppResult<()>
pub async fn extract_archive(archive: &Path, dest: &Path, on_progress: Option<ProgressFn>) -> AppResult<()>
pub async fn unpack_nested_archives(dir: &Path) -> AppResult<()>
pub struct ZipEntryInfo { pub name: String, pub directory: bool, pub unix_mode: u32 }
pub fn read_zip_entries(archive: &Path) -> AppResult<Vec<ZipEntryInfo>>
pub async fn extract_selected_zip(archive: &Path, dest: &Path, prefix: &str, names: &HashSet<String>) -> AppResult<()>

// services/installer.rs
pub fn resolve_install_dir(state: &AppState, port_id: &str) -> PathBuf
pub async fn install_port(state: &AppState, port_id: &str, cancel: &CancellationToken) -> AppResult<InstalledPort>

// services/uninstall.rs
pub fn uninstall_port(state: &AppState, port: &PortConfig, keep_settings: bool) -> AppResult<()>

// services/library.rs
pub fn build_library(state: &AppState, update_results: &[UpdateCheckResult]) -> AppResult<Vec<LibraryEntry>>
pub fn build_catalog(state: &AppState) -> AppResult<Vec<PortConfig>>

// services/rom_library.rs
pub async fn import_rom_for_port(state: &AppState, port: &PortConfig, source_path: &Path) -> AppResult<RomStatus>
pub fn get_rom_status(state: &AppState, port: &PortConfig) -> RomStatus

// services/updater.rs (never returns Err; failures are embedded per port)
pub async fn check_for_updates(state: &AppState, force: bool) -> Vec<UpdateCheckResult>
pub async fn check_for_self_update(state: &AppState, force: bool) -> SelfUpdateInfo

// services/user_files.rs
pub fn matches_user_pattern(rel_path: &str, patterns: &[String]) -> bool
pub fn collect_user_files(root: &Path, patterns: &[String]) -> Vec<String>

// services/launcher.rs
pub struct LaunchManager { /* fields owned by launcher stream */ }
impl LaunchManager {
    pub fn new(app: AppHandle, db: Arc<Db>, platform: Platform) -> Self;
    pub fn is_running(&self, port_id: &str) -> bool;
    pub async fn launch(self: &Arc<Self>, port: &PortConfig, entry: &LibraryEntry) -> AppResult<()>;
    pub fn stop(&self, port_id: &str);
}

// services/mods.rs
pub fn resolve_mods_dir(platform: Platform, installed: &InstalledPort, config: &PortModsConfig) -> PathBuf
pub async fn get_mods(state: &AppState, port: &PortConfig, installed: &InstalledPort) -> AppResult<ModCatalog>
pub async fn install_mod(state: &AppState, port: &PortConfig, installed: &InstalledPort, mod_id: &str) -> AppResult<ModCatalog>
pub async fn uninstall_mod(state: &AppState, port: &PortConfig, installed: &InstalledPort, mod_id: &str) -> AppResult<ModCatalog>

// services/steam.rs
pub struct AddSteamShortcutInput { pub app_name: String, pub exe: String, pub start_dir: String, pub icon_path: Option<PathBuf> }
pub fn steam_shortcut_app_id(exe: &str, app_name: &str) -> u32
pub fn list_shortcut_app_ids(platform: Platform, home: &Path) -> HashSet<u32>
pub fn add_shortcut(platform: Platform, home: &Path, input: AddSteamShortcutInput) -> AppResult<String>
pub fn remove_shortcut(platform: Platform, home: &Path, app_name: &str, exe: &str) -> AppResult<()>

// services/self_update.rs
pub async fn perform_self_update(state: &AppState) -> AppResult<()>
```

`AppState` lives in `src-tauri/src/state.rs`:
- `app: AppHandle`, `platform: Platform`, `paths: AppPaths`
- `home_dir`, `default_root_install_dir`
- `db: Arc<Db>`, `http: reqwest::Client`, `launch: Arc<LaunchManager>`,
  `install: Arc<InstallQueue>`, `update_results: Mutex<Vec<UpdateCheckResult>>`
- helpers: `emit(MainEvent)`, `settings_data()`, `root_install_dir()`,
  `github_token()`, `port_dir_override(id)`, `install_dir_for(id)`

Commands are thin wrappers in `commands/`; the JS shim calls them through
Tauri `invoke` with these names/args (camelCase keys):

| JS method | command | args |
| --- | --- | --- |
| getLibrary | `library_get` | — |
| getCatalog | `catalog_get` | — |
| checkForUpdates | `updates_check` | `{ force }` |
| installUpdate | `update_install` | — |
| startInstall | `install_start` | `{ portId }` |
| cancelInstall | `install_cancel` | `{ portId }` |
| pickRom | `rom_pick` | `{ portId }` |
| importRom | `rom_import` | `{ portId, filePath }` |
| getRomStatus | `rom_status` | `{ portId }` |
| launch | `launch_start` | `{ portId }` |
| stopLaunch | `launch_stop` | `{ portId }` |
| showFolder | `port_show_folder` | `{ portId }` |
| openRepo | `port_open_repo` | `{ portId }` |
| openExternal | `shell_open_external` | `{ url }` |
| addSteamShortcut | `steam_add_shortcut` | `{ portId, iconData }` (base64 `string \| null`) |
| removeSteamShortcut | `steam_remove_shortcut` | `{ portId }` |
| uninstall | `uninstall_start` | `{ portId, keepSettings }` |
| exportLog | `log_export` | `{ portId, content }` |
| getMods | `mods_get` | `{ portId }` |
| installMod | `mods_install` | `{ portId, modId }` |
| uninstallMod | `mods_uninstall` | `{ portId, modId }` |
| getSettings | `settings_get` | — |
| setSettings | `settings_set` | `{ patch }` |
| setPortDirOverride | `settings_set_port_dir_override` | `{ portId, dir }` |
| pickDirectory | `dialog_pick_directory` | — |
| window controls | `window_minimize`, `window_toggle_maximize`, `window_close`, `window_is_maximized` | — |

Events: Rust emits `portyoshka:event` with a `MainEvent` JSON payload and
`portyoshka:windowState` with a `boolean`.

Error handling: services return `AppResult<T>` (`error::AppError` with an
`ErrorCode`). Commands return `Result<T, AppErrorInfo>`; the frontend shim
turns a rejected invoke into `{ ok: false, error }`, which reproduces the
Electron `IpcResult` shape exactly. Messages/codes should match the TS
implementation.

Conventions:
- Sync/blocking work (zip/tar I/O, hashing) runs inside
  `tauri::async_runtime::spawn_blocking`, checked with `CancellationToken`.
- Use `?` and `AppError::io` / `AppError::new(ErrorCode::..., ...)`.
- Never use `unwrap()` on user/IO paths; `unwrap_or_else(|e| e.into_inner())` is
  fine for mutex poisoning.
- Emit `InstallProgress` / `SelfUpdateProgress` / `LaunchOutput` / `LaunchExit` /
  `LaunchRestarted` through `state.emit(...)` with the same stage/percent
  semantics as `installer.ts`/`launcher.ts`.

## Acceptance per stream

- registry: all 28 ports and the same platform visibility as the TS registry;
  `cargo check` clean.
- net: downloads verify size + sha256 digest, extraction refuses zip-slip and
  tar symlinks, nested archives unpack, GitHub + GitLab latest-release parsing
  (incl. prerelease fallback and rate-limit errors).
- lifecycle: install → verify → extract → preserve `preserveOnUpdate` files →
  swap dirs → DB upsert; update in place; uninstall + keepSettings behaviour;
  ROM import with sha1/md5 validation; library/catalog/update-check parity.
- launcher: spawn with cwd = exe dir, stdout/stderr events, exit event with
  playtime accounting, stop kills descendants (Windows `taskkill /T`, Unix
  process group), AppImage FUSE fallback relaunch, ROM staging rules
  (`native-wizard`, `copy-to-working-dir`, `copy-to-exe-dir`, `cli-arg`).
- extras: GameBanana + index mod catalogs, folder-per-mod and flat-files
  install/uninstall, binary VDF Steam shortcuts (add/remove/list, CRC app id,
  Steam-running guard), self-update download/open/exit flow.
- frontend: `window.portyoshka` shim with identical typing, window controls,
  native drag-drop ROM injection, `tsc --noEmit` + `vite build` clean.

## Status

The port is complete on `main` (2026-11-03):

- **Rust:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`
  and `cargo test` are clean (107 unit tests + 3 `#[ignore]`d live-network tests).
- **Frontend:** `npm run typecheck`, `npm run lint`, `npm run build:web` clean.
- **Production build:** `npm run build` produces a release executable
  (`src-tauri/target/release/portyoshka.exe`, ~11 MB) plus NSIS and MSI
  installers in `src-tauri/target/release/bundle/`.
- **Live smoke:** the release binary was launched and driven on Windows:
  - it read the existing Electron `portyoshka.db` from `%APPDATA%/Portyoshka`
    (5 installed ports, playtime, ROM links all shown, proving DB compatibility)
  - the live GitHub update check found and displayed real port updates
  - the library rendered all 28 ports with icons, fonts and states
  - the Mods view loaded the live GameBanana catalog for Ship of Harkinian
  - the Settings dialog loaded/saved settings and listed per-port overrides
  - custom titlebar window controls (maximize → restore, close) worked and the
    maximize/restore icon followed the `portyoshka:windowState` event
- **Live network stack:** `cargo test --test live_api -- --ignored` passes
  (GitHub latest-release + asset matching, GitLab latest release,
  download + size/progress + sha1/md5 hashing).

Known gaps / follow-ups:

- The macOS bundle is not built in CI (no macOS runner); `npm run build` on a
  Mac should work but is untested.
- The Unix-only launcher paths (`process_group`, `killpg`, signal-name mapping)
  compile only on Unix and were not runtime-tested on this Windows machine.
- A full end-to-end install through the UI was not exercised against a live
  port release; the installer pipeline is covered by unit tests plus the live
  download/hash/extract tests, so a manual install is still the pre-tag check.
- Existing Electron installs should be uninstalled before installing the Tauri
  build (same user-data directory is reused; see README).
