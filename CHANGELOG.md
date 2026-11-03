# Changelog

## Unreleased — Rust/Tauri rewrite

- Rebuilt the app on Rust: the Electron/Node main process is replaced by a Tauri 2 shell and a Rust backend (registry, SQLite via `rusqlite`, GitHub/GitLab release client, downloader, archive extraction, installer, launcher, mods, Steam shortcuts, self-updater)
- The React renderer is unchanged visually; the preload bridge is replaced by `src/renderer/portyoshka.ts` on top of Tauri `invoke`/`listen`, including native file-drop ROM attachment for the Tauri webview
- Same SQLite schema and user-data directory, so an existing Electron library is reused (uninstall the Electron build before installing the Tauri build)
- App icon, CI and release workflows rebuilt for Tauri; release artifacts keep the `Portyoshka-<version>-<OS>[-Setup].<ext>` names the self-updater looks for
- No Node runtime is needed by the shipped app; Linux requires WebKitGTK 4.1, Windows requires the WebView2 runtime
- Fixed the top-bar update badge (and the update dialog) staying stale after a port or self update finished — the renderer now clears the satisfied update as soon as the install resolves, matching the card state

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
