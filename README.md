# Portyoshka

A desktop launcher for fan-made native PC ports of classic console games. Install, update, and launch ports straight from their official GitHub or GitLab releases — no manual downloading, unzipping, or fiddling with AppImages.

Built with **Rust** (Tauri 2 shell and backend), React, TypeScript, and Zustand.

## Screenshots

![Portyoshka library](screenshots/library.png)

> Keep this up to date when the UI changes noticeably — drop a new PNG at `screenshots/library.png` and update the embed.

## Features

- **One-click install** — picks the right release asset for your OS and platform, downloads it, verifies it, and extracts it; multiple installs queue up one at a time
- **ROM handling** — drag a ROM onto a port's card or pick it in the dialog; Portyoshka validates the hash where the port publishes one
- **Updates** — checks the port's GitHub or GitLab releases and updates in place, preserving your saves and extracted game data
- **Self-updater** — Portyoshka checks its own GitHub releases on launch (and via the "Check for updates" button) and can update itself: AppImage downloads and replaces itself, Windows launches the new installer
- **Playtime tracking** — records play time per port and shows when you last played
- **Repository links** — open any port's GitHub or GitLab repository directly from the library, even before installing it
- **Mods** — browse a mod directory with search and categories, install, update and remove mods, and jump to the mod's page (GameBanana for the HarbourMasters ports, the community index for Gen1Recomp)
- **Add to Steam** — one click adds a port to your Steam library with its icon, toggles to remove
- **Clean launches** — launches, monitors, and kills the port's processes properly (handles AppImage FUSE quirks and child processes)
- **Cross-platform** — Windows, macOS, and Linux

## Supported ports

| Port | Game | Requires |
| --- | --- | --- |
| [Shipwright](https://github.com/HarbourMasters/Shipwright) | The Legend of Zelda: Ocarina of Time | US OoT ROM (`*.z64`, SHA-1 verified) |
| [2Ship 2 Harkinian](https://github.com/HarbourMasters/2ship2harkinian) | The Legend of Zelda: Majora's Mask | US / EU MM ROM (SHA-1 verified) |
| [Ghostship](https://github.com/HarbourMasters/Ghostship) | Super Mario 64 | US or JP SM64 ROM (`*.z64`, SHA-1 verified) |
| [Starship](https://github.com/HarbourMasters/Starship) | Star Fox 64 | US 1.0 / 1.1 SF64 ROM |
| [Spaghetti Kart](https://github.com/HarbourMasters/SpaghettiKart) | Mario Kart 64 | US MK64 ROM |
| [Lighthouse](https://github.com/HarbourMasters/Lighthouse) | Banjo-Kazooie | US 1.0 / 1.1, JP, or PAL B-K ROM |
| [PaperBoat](https://github.com/HarbourMasters/PaperBoat) | Paper Mario | US Paper Mario ROM (SHA-1 verified) |
| [Dusklight](https://github.com/TwilitRealm/dusklight) | The Legend of Zelda: Twilight Princess | GameCube ISO (accepted by extension, not hash-verified) |
| [Gen1Recomp](https://github.com/bryanthaboi/gen1recomp) | Pokémon Red, Blue & Yellow | None — the game imports your US Red/Blue/Yellow (or Gold/Silver/Crystal) ROM itself through its own launcher |
| [Banjo: Recompiled](https://github.com/BanjoRecomp/BanjoRecomp) | Banjo-Kazooie | None — the game asks for the US 1.0 ROM in its own menu |
| [Bomberman 64: Recompiled](https://github.com/RevoSucks/BM64Recomp) | Bomberman 64 | None — the game asks for the US ROM in its own menu |
| [Bomberman Hero: Recompiled](https://github.com/RevoSucks/BMHeroRecomp) | Bomberman Hero | None — the game asks for the US ROM in its own menu |
| [Dinosaur Planet: Recompiled](https://github.com/DinosaurPlanetRecomp/dino-recomp) | Dinosaur Planet (prototype) | None — the game asks for the prototype ROM in its own menu |
| [Donkey Kong 64: Recompiled](https://github.com/Rainchus/Donkey-Kong-64-Recompiled) | Donkey Kong 64 | None — the game asks for the US ROM in its own menu |
| [Perfect Dark](https://github.com/perfect-dark-pc-port/perfect_dark) | Perfect Dark | NTSC US ROM (md5 verified), copied next to the game as `data/pd.ntsc-final.z64` |
| [Dr. Mario 64 Recompiled+](https://github.com/theboy181/drmario64_recomp_plus) | Dr. Mario 64 | None — the game asks for the US ROM itself at runtime |
| [Extreme-G: Recompiled](https://gitlab.com/sonicdcer/ExtremeGRecomp) | Extreme-G | None — the game asks for the US 1.0 ROM in its own menu |
| [Goemon 64: Recompiled](https://github.com/klorfmorf/Goemon64Recomp) | Mystical Ninja Starring Goemon | None — the game asks for the US ROM in its own menu |
| [Harvest Moon 64: Recompiled](https://github.com/HarvestMoon64Recomp/HarvestMoon64Recomp) | Harvest Moon 64 | None — the game asks for the US ROM in its own menu |
| [Mega Man 64: Recompiled](https://github.com/MegaMan64Recomp/MegaMan64Recompiled) | Mega Man 64 | None — the game asks for the US ROM in its own menu |
| [Quest 64: Recompiled](https://github.com/Rainchus/Quest64-Recomp) | Quest 64 | None — the game asks for the US ROM in its own menu |
| [Snowboard Kids 2: Recompiled](https://github.com/cdlewis/snowboardkids2-recomp) | Snowboard Kids 2 | None — the game asks for the US ROM in its own menu |
| [Space Station Silicon Valley: Recompiled](https://github.com/Cellenseres/SSSV_Recomp) | Space Station Silicon Valley | None — the game asks for the US 1.0 ROM in its own menu |
| [WCW vs. nWo World Tour: Recompiled](https://github.com/jessetbh/WCWvsNWOWorldTourRecomp) | WCW vs. nWo World Tour | None — the game asks for the US ROM itself |
| [WCW/nWo Revenge: Recompiled](https://github.com/jessetbh/WCWnWoRevengeRecomp) | WCW/nWo Revenge | None — the game asks for the US ROM itself |
| [Zelda 64: Recompiled](https://github.com/Zelda64Recomp/Zelda64Recomp) | The Legend of Zelda: Majora's Mask | None — the game asks for the US ROM in its own menu |
| [A Link to the Past Recompiled](https://github.com/mstan/ZeldaAlttPSNESRecomp) | The Legend of Zelda: A Link to the Past | None — the game asks for the US `.sfc` or `.smc` ROM in its own launcher |
| [Snap64 Recomp](https://github.com/JackandBeans/Snap64Recomp) | Pokemon Snap | US ROM (`pokemonsnap.z64`, SHA-1 verified) |

Ports are listed on the platform where they publish builds — e.g. some ports have no macOS release, so they won't appear on macOS.

## Requirements

- **A legitimate ROM dump** of each game you want to play, from your own cartridge/disc. Portyoshka never downloads or hosts game ROMs.
- **Windows:** the WebView2 runtime (preinstalled on Windows 10/11) — no extra downloads.
- **Linux:** WebKitGTK 4.1 (`libwebkit2gtk-4.1`), which most current distros already ship. If your distro lacks FUSE, AppImages still run (Portyoshka auto-extracts them). Ubuntu users on some ports may need `zenity`/`kdialog` for in-game ROM pickers.
- **macOS:** the Tauri build is not shipped yet; build it locally (see below).
- 4+ GB free disk per port — the ports and their extracted assets are large.

## Windows Smart App Control

Windows 11's Smart App Control (and SmartScreen on older Windows) can block unsigned executables. The durable fix is Authenticode code signing — signed builds pass both.

Releases are signed automatically when the repo has these secrets:

- `WINDOWS_CERT_PFX` — your code signing certificate (`.pfx`) encoded as base64
- `WINDOWS_CERT_PASSWORD` — the certificate password

The release workflow decodes the certificate and signs the app executable and the NSIS installer. An EV (Extended Validation) certificate gets instant reputation; a standard one builds it over time.

For end users stuck on an unsigned dev build: right-click the downloaded file → Properties → check **Unblock**, or run it via Windows Security → App & browser control → Smart App Control settings (turning Smart App Control off is permanent on that device).

## Development

```sh
npm install
npm run dev        # tauri dev: Vite renderer + Rust backend
npm run build      # tauri build: release app + installers for the current OS
npm run make       # alias for tauri build
npm run typecheck  # tsc --noEmit
npm run lint       # eslint
npm run fmt        # cargo fmt --manifest-path src-tauri/Cargo.toml
cargo check        # from src-tauri/
cargo test         # from src-tauri/
```

Notes:

- Requires the **Rust toolchain** (stable; MSVC build tools on Windows).
- Linux needs the Tauri system packages to build: `libwebkit2gtk-4.1-dev libappindicator3-dev librsvg2-dev patchelf`, plus `rpm` and `squashfs-tools` if you build the RPM/AppImage bundles.
- The renderer can't run in a plain browser (it needs the Rust backend); use `npm run dev`.
- `npm run smoke` is gone. The Rust port relies on `cargo test` (unit tests for registry, installer helpers, extractor, hashes, mods, VDF, updater). A live end-to-end download check is still a manual pre-tag step: install one small port from the running app.
- The SQLite database and the user-data directory (`%APPDATA%/Portyoshka`, `~/.config/Portyoshka`, `~/Library/Application Support/Portyoshka`) are identical to the Electron build, so an existing library is picked up.

## Architecture

The short version:

- **Shell:** Tauri 2 (`src-tauri/`). Entry points: `src-tauri/src/main.rs` → `src-tauri/src/lib.rs` (plugins, managed `AppState`, IPC handler registration).
- **Contract:** `src/shared/types.ts` defines the `PortyoshkaApi` payload shapes and the `MainEvent` union. Rust mirrors them in `src-tauri/src/models.rs` (serde, camelCase).
- **Bridge:** `src/renderer/portyoshka.ts` builds the same `window.portyoshka` object the Electron preload used, on top of Tauri `invoke`/`listen`, and folds errors back into the `{ ok, data } | { ok: false, error }` shape the renderer expects. Commands live in `src-tauri/src/commands/`.
- **Services:** `src-tauri/src/services/` — `http` (GitHub/GitLab releases), `downloader`, `extractor`, `installer`, `launcher`, `mods`, `steam`, `self_update`, `updater`, `rom_library`, `settings`, `library`, `uninstall`.
- **Database:** SQLite via `rusqlite` (bundled), WAL + foreign keys, same append-only migration list as the Electron build (`src-tauri/src/db.rs`).
- **Ports:** `src-tauri/src/registry.rs`, one `PortConfig` per supported port pointing at a GitHub or GitLab repo, its release asset glob, executable name, ROM spec, and `preserveOnUpdate` globs.
- **Frontend:** React 18 + Zustand in `src/renderer/`, styled by the single `src/renderer/index.css` (CSS custom-property tokens, vendored M PLUS 1 fonts).

## Making a release

Releases are built and published automatically by GitHub Actions when you push a `v*` tag — and the launcher's self-updater picks them up, so users on the AppImage update in place.

### 1. Bump the version

Edit `version` in `package.json`, `src-tauri/Cargo.toml` and `src-tauri/tauri.conf.json`, add a `## <version>` section to `CHANGELOG.md` (its bullets become the release notes), then commit and tag. (CI overrides the version from the tag at build time, so artifacts always match the release number — but bump it anyway so local builds are correct too.)

```sh
git tag v1.2.0
git push origin main
git push origin v1.2.0
```

Pushing a `v*` tag triggers the GitHub Actions workflow, which builds all artifacts, renames them with the OS in the filename, and publishes the GitHub Release automatically:

| Platform | File | What it is |
| --- | --- | --- |
| Windows | `Portyoshka-1.2.0-Windows-Setup.exe` | NSIS installer |
| Linux | `Portyoshka-1.2.0-Linux.AppImage` | Portable, run on any distro (needs FUSE; Portyoshka auto-extracts the AppImages it launches) |
| Linux | `Portyoshka-1.2.0-Linux.deb` | Debian/Ubuntu package |
| Linux | `Portyoshka-1.2.0-Linux.rpm` | Fedora/RHEL package |

macOS builds are not automated yet — run `npm run build` on a Mac.

### 2. Building locally

Each platform's installer must be built **on that platform**:

```sh
npm install
npm run build
```

Artifacts land in `src-tauri/target/release/bundle/` (`nsis/`, `deb/`, `rpm/`, `appimage/`, `dmg/`). Building the AppImage locally needs `mksquashfs` on `PATH` (`squashfs-tools` package: `sudo pacman -S squashfs-tools` on Arch/CachyOS, `sudo apt install squashfs-tools` on Debian/Ubuntu).

### 3. Create the GitHub Release (manual fallback)

The workflow publishes releases automatically. If you do it by hand instead:

1. Push the tag, then go to **Releases → Draft a new release** (or use `gh release create`).
2. Choose the tag, title it `v1.2.0`.
3. Attach every artifact from `src-tauri/target/release/bundle/` (renamed as in the table above).
4. Publish. Users install the right artifact for their OS.

### Known caveats

- **Unsigned binaries**: without code signing, Windows shows a SmartScreen "unknown publisher" warning and macOS shows a "damaged/unverified" warning (users right-click → Open). This is expected for a hobby project; signing certificates can be added later.
- **Upgrading from the 1.3.8 Electron build**: install the Tauri build over it, or uninstall the old app first. Windows reuses the same per-user folder, so the 1.5+ installer also cleans up the old Squirrel files before copying its own. If the installer offers to uninstall the old version and then shows **"Unable to uninstall!"**, that dialog is cosmetic: Squirrel finished removing the app but returned a non-zero exit code. Close it, choose "Do not uninstall", and continue — the installer removes the leftovers. Your library database, installed ports and ROM cache live in the user-data directory (`%APPDATA%\Portyoshka` on Windows) and are reused, so nothing needs re-importing.
- **Linux WebKitGTK**: Tauri uses the system webview instead of bundling Chromium, which keeps the binary small (~10 MB vs ~100 MB) but requires `libwebkit2gtk-4.1` at runtime.
- **Test before tagging**: run `cargo fmt --check`, `cargo clippy`, `cargo test`, `npm run typecheck` and `npm run build:web` on the same machine before cutting the tag.

## Legal

Portyoshka is an unofficial fan project. It is not affiliated with Nintendo, or with the port projects' authors — it merely downloads their releases from GitHub/GitLab and helps you run them. Game ROMs are not distributed; you must provide your own legally obtained copies. This project is MIT licensed; see the port projects' licenses for their terms.
