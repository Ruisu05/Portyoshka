# Changelog

## 1.5.3

- Linux: Ship of Harkinian now installs and updates from standalone AppImage releases (9.3.3 and newer packaging), while retaining legacy ZIP support and existing user-file preservation.

## 1.5.2

- Windows: background helper processes no longer flash a console window. The Steam registry lookup (run every library refresh, including the periodic refresh while a port is running) and the `tasklist`/`taskkill` helpers now start with `CREATE_NO_WINDOW`

## 1.5.1

- Windows installer: clean up leftovers from the 1.3.8 Electron/Squirrel install (stale `Update.exe`, `app-*`, `packages` and `.dead` files plus the old uninstall entry) before copying the Tauri files, so upgrading no longer mixes Squirrel debris into the per-user install folder
- README: document the cosmetic "Unable to uninstall!" dialog shown when upgrading from the Electron build

## 1.5

- Portyoshka now runs on Rust: the Electron/Node main process is replaced by a Tauri 2 shell and a Rust backend (registry, SQLite via `rusqlite`, GitHub/GitLab release client, downloader, archive extraction, installer, launcher, mods, Steam shortcuts, self-updater)
- The React renderer is unchanged visually; the preload bridge is replaced by `src/renderer/portyoshka.ts` on top of Tauri `invoke`/`listen`, including native file-drop ROM attachment for the Tauri webview
- Same SQLite schema and user-data directory, so an existing Electron library is reused (uninstall the Electron build before installing the Tauri build)
- App icon, CI and release workflows rebuilt for Tauri; release artifacts keep the `Portyoshka-<version>-<OS>[-Setup].<ext>` names the self-updater looks for
- No Node runtime is needed by the shipped app; Linux requires WebKitGTK 4.1, Windows requires the WebView2 runtime
- Fixed the top-bar update badge (and the update dialog) staying stale after a port update finished — the renderer now clears the satisfied update as soon as the install resolves, matching the card state (a Linux `.deb` self-update keeps its badge until the package is actually installed, since that path only opens the installer)
- Fixed Steam shortcut writes for paths containing spaces: binary-VDF strings are stored raw (no escaping), so the previous writer's quoted-string escaping could corrupt quoted `exe`/`StartDir` values; `shortcuts.vdf` updates are now also written atomically via a temp file + rename
- The installer now verifies the downloaded release contains the expected executable *before* replacing an existing install (and rolls back to the old version if finalizing fails), so a mis-packaged release can no longer destroy a working port install
- Installs and uninstalls refuse shared/sensitive targets (the install root, home, app-data dir or another port's folder), so a per-port directory override can no longer delete other ports' installs, saves and mods; interrupted installs clean up their stale `.staging-*`/`.old-*` siblings
- `keepSettings` uninstall backups now remap files onto the new executable's versioned folder when reinstalling (Snap64 Recomp's `saves/`, `photos/`, settings and textures were previously restored next to the old version's folder)
- Installer/ROM database writes now surface failures instead of ending with a "done" UI but nothing persisted
- Fixed the ROM drag-and-drop highlight staying on a card after the cursor left it, and Windows home-directory detection now prefers `USERPROFILE` (like Electron) over a dev-shell `HOME`
- Windows disk-full errors from `ERROR_HANDLE_DISK_FULL` are now reported as `DISK_FULL`, and the release workflow signs the bundled app executable (Tauri `signCommand`) rather than only the outer installer
- Launcher: Unix "Stop" now signals descendant processes collected from `/proc` before the wrapper exits (AppImage runtimes can move the game into another session), and spawn failures are returned as errors instead of racing with the renderer's log reset
- Mod installs keep `DOWNLOAD_FAILED` (with the HTTP status) instead of reporting network problems, use content-detected tar extraction, guard manifest reads against catalog-supplied ids, and downloads now fail after 60s of a stalled connection instead of hanging
- First launch renders the library immediately instead of waiting for the 28-port update sweep, which now checks repositories with bounded concurrency
- Faster startup: the window shows a static branded splash before the webview bundle loads, the last library/settings/update state is cached and painted on the next launch, and only below-the-fold cover art is lazily decoded
- Settings no longer save a blank install directory or erase the GitHub token when opened before settings loaded; relative install paths are resolved like the Electron build's `path.resolve`
- Linux/macOS: the frameless window can now be dragged (Tauri drag region) and resized (edge/corner grips) — the Electron-only `-webkit-app-region` CSS does nothing outside WebView2
- Added IPC contract tests covering the serde payloads (`MainEvent`, `LibraryEntry`, `UpdateCheckResponse`, mod catalog)

## 1.3.8
- Added PaperBoat (HarbourMasters' Paper Mario port)
- Drag a ROM file straight onto a port's card or list row to attach it
- List view now offers the same actions as grid view: output, mods, ROM choice and the per-port menu

## 1.3.7
- Redesigned the UI: graphite surfaces, M PLUS 1 typography, a single top bar and cover art as the centre of every library card
- Added cover art for the 19 ports that were missing icons, so every port shows its game
- Moved routine card actions (ROM, Steam, folder, repository, uninstall) into a per-card menu
- Improved keyboard focus states, text contrast and reduced-motion support

## 1.3.6
- Relaxed HarbourMasters asset matching to follow platform names instead of release-specific build prefixes

## 1.3.5
- Added The Legend of Zelda: A Link to the Past Recompiled
- Added Snap64 Recomp (Pokemon Snap)
- Added repository buttons for ports before installation
- Preserved user files when updating ports whose executable moves between versioned archive folders

## 1.3.4
- Seventeen new ports: Banjo: Recompiled, Bomberman 64: Recompiled, Bomberman Hero: Recompiled, Dinosaur Planet: Recompiled, Donkey Kong 64: Recompiled, Perfect Dark, Dr. Mario 64 Recompiled+, Extreme-G: Recompiled, Goemon 64: Recompiled, Harvest Moon 64: Recompiled, Mega Man 64: Recompiled, Quest 64: Recompiled, Snowboard Kids 2: Recompiled, Space Station Silicon Valley: Recompiled, WCW vs. nWo World Tour: Recompiled, WCW/nWo Revenge: Recompiled and Zelda 64: Recompiled
- GitLab release support (Extreme-G: Recompiled publishes on GitLab)
- Installer now unpacks nested archives, detects archive type by content, and preserves symlinks inside macOS app bundles
- Releases that only have prereleases now install the newest one instead of failing
- Hidden the Output button for the recomp ports that print nothing to the console
- Fixed the version pill showing a doubled "v" (e.g. "vv0.2.56") for tags that already start with v

## 1.3.3
- Search box placeholder now just says "Search" (it filters the whole library, not only installed ports)

## 1.3.2
- Redesigned the whole UI: custom window titlebar with native window controls, new header with Library / Mods & Tools / Downloads tabs and a global library search (Ctrl+K)
- The port catalog is gone — every port now lives in the library, with filters for All / Installed / Not Installed / Needs Attention, sorting and grid/list layouts
- New Downloads page tracking active installs with progress and a completed-downloads history
- ROM-unverified ports (Gen1Recomp) no longer count as "needs attention"

## 1.3.1
- Windows: optional Authenticode signing for the app and installer so Smart App Control / SmartScreen stops blocking it (set WINDOWS_CERT_PFX / WINDOWS_CERT_PASSWORD secrets, or WINDOWS_CERT_FILE / WINDOWS_CERT_PASSWORD locally)

## 1.3.0
- Mods page: browse a mod directory with search and categories, install, update and remove mods, and open the mod's page (Gen1Recomp community index; GameBanana for Ship of Harkinian, 2 Ship 2 Harkinian, Starship, Ghostship, SpaghettiKart and Lighthouse — non-mod submissions filtered out)
- Layout now adapts to the window size

## 1.2.1
- Hid the Output button for ports that produce no console output (Gen1Recomp)

## 1.2.0
- Added Gen1Recomp (Pokémon Red, Blue & Yellow) to the catalog

## 1.1.2
- Added playtime tracking per port
- Added "Add to Steam" button (uses the port's icon, toggles to remove)

## 1.1.1
- Show the app version in Settings

## 1.1.0
- Self-updater: Portyoshka checks its own GitHub releases
- "Check for updates" also checks for Portyoshka itself
