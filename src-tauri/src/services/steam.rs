//! Steam shortcut integration.
//!
//! Mirrors `src/main/services/steamShortcuts.ts` from the Electron build: work
//! out where the most recently used Steam account keeps `shortcuts.vdf`, compute
//! the app id Steam derives from a non-Steam shortcut (CRC-32 of `exe + name`
//! with the high bit set) and add/remove entries while backing up the original
//! file. Steam overwrites `shortcuts.vdf` when it exits, so every mutation is
//! refused while Steam is running.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::error::{AppError, AppResult, ErrorCode};
use crate::models::Platform;
use crate::process::hidden_command;
use crate::services::binvdf::{self, Value};

const STEAM_RUNNING_MESSAGE: &str =
    "Steam is running. Quit Steam first — it overwrites shortcuts.vdf on exit.";
const STEAM_NOT_FOUND_MESSAGE: &str =
    "Steam installation not found. Install Steam and sign in once first.";
const NO_ACCOUNT_MESSAGE: &str = "No Steam user account found. Sign in to Steam once first.";

pub struct AddSteamShortcutInput {
    pub app_name: String,
    pub exe: String,
    pub start_dir: String,
    pub icon_path: Option<PathBuf>,
}

struct ShortcutsFile {
    path: PathBuf,
    exists: bool,
}

fn crc_table() -> &'static [u32; 256] {
    static TABLE: OnceLock<[u32; 256]> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = [0u32; 256];
        for (index, slot) in table.iter_mut().enumerate() {
            let mut value = index as u32;
            for _ in 0..8 {
                value = if value & 1 != 0 {
                    0xEDB8_8320 ^ (value >> 1)
                } else {
                    value >> 1
                };
            }
            *slot = value;
        }
        table
    })
}

/// CRC-32 (IEEE 802.3) over `input`. The Electron implementation hashes the
/// UTF-16 code units of the string, so non-ASCII names are hashed the same way.
fn crc32(input: &str) -> u32 {
    let table = crc_table();
    let mut crc: u32 = 0xFFFF_FFFF;
    for unit in input.encode_utf16() {
        let index = ((crc ^ u32::from(unit)) & 0xFF) as usize;
        crc = table[index] ^ (crc >> 8);
    }
    crc ^ 0xFFFF_FFFF
}

/// Steam shortcut app id: CRC-32 of `exe + appName` with the high bit set.
pub fn steam_shortcut_app_id(exe: &str, app_name: &str) -> u32 {
    crc32(&format!("{exe}{app_name}")) | 0x8000_0000
}

/// `HKCU\Software\Valve\Steam\SteamPath` via `reg query`, best effort.
fn windows_steam_path() -> Option<PathBuf> {
    let output = hidden_command("reg")
        .args(["query", "HKCU\\Software\\Valve\\Steam", "/v", "SteamPath"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        if let Some(index) = line.find("REG_SZ") {
            let value = line[index + "REG_SZ".len()..].trim();
            if !value.is_empty() {
                return Some(PathBuf::from(value));
            }
        }
    }
    None
}

/// Steam's `userdata` directory for this platform, if Steam is installed.
fn steam_userdata_dir(platform: Platform, home: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    match platform {
        Platform::Windows => {
            if let Some(steam_path) = windows_steam_path() {
                candidates.push(steam_path.join("userdata"));
            }
        }
        Platform::Linux => {
            candidates.push(
                home.join(".local")
                    .join("share")
                    .join("Steam")
                    .join("userdata"),
            );
            candidates.push(
                home.join(".var")
                    .join("app")
                    .join("com.valvesoftware.Steam")
                    .join(".local")
                    .join("share")
                    .join("Steam")
                    .join("userdata"),
            );
        }
        Platform::Macos => candidates.push(
            home.join("Library")
                .join("Application Support")
                .join("Steam")
                .join("userdata"),
        ),
    }
    candidates.into_iter().find(|dir| dir.exists())
}

/// Newest numeric account directory (ignoring the shared `0` directory).
fn pick_account_dir(userdata_dir: &Path) -> AppResult<PathBuf> {
    let entries = std::fs::read_dir(userdata_dir)
        .map_err(|err| AppError::io("Could not read the Steam userdata folder", err))?;
    let mut accounts: Vec<(String, std::time::SystemTime)> = Vec::new();
    for entry in entries.flatten() {
        let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
        if !is_dir {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.is_empty() || name == "0" || !name.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        // An unreadable account folder still counts, ordered as if untouched.
        let modified = entry
            .metadata()
            .and_then(|metadata| metadata.modified())
            .unwrap_or(std::time::UNIX_EPOCH);
        accounts.push((name, modified));
    }
    accounts.sort_by_key(|(_, modified)| std::cmp::Reverse(*modified));
    let Some((name, _)) = accounts.into_iter().next() else {
        return Err(AppError::new(ErrorCode::SteamNotFound, NO_ACCOUNT_MESSAGE));
    };
    Ok(userdata_dir.join(name).join("config"))
}

/// Best-effort detection of a running Steam client.
fn is_steam_running(platform: Platform) -> bool {
    match platform {
        Platform::Windows => match hidden_command("tasklist").output() {
            Ok(output) => String::from_utf8_lossy(&output.stdout)
                .to_ascii_lowercase()
                .contains("steam.exe"),
            Err(_) => false,
        },
        Platform::Linux => {
            let Ok(entries) = std::fs::read_dir("/proc") else {
                return false;
            };
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.bytes().all(|byte| byte.is_ascii_digit()) {
                    continue;
                }
                if let Ok(comm) = std::fs::read_to_string(entry.path().join("comm")) {
                    if comm.trim() == "steam" {
                        return true;
                    }
                }
            }
            false
        }
        Platform::Macos => false,
    }
}

/// TS `quoteIfNeeded`: wrap values that contain whitespace in double quotes.
fn quote_if_needed(value: &str) -> String {
    if value.chars().any(char::is_whitespace) {
        format!("\"{value}\"")
    } else {
        value.to_owned()
    }
}

fn resolve_shortcuts_file(platform: Platform, home: &Path) -> AppResult<Option<ShortcutsFile>> {
    let Some(userdata_dir) = steam_userdata_dir(platform, home) else {
        return Ok(None);
    };
    let config_dir = pick_account_dir(&userdata_dir)?;
    let path = config_dir.join("shortcuts.vdf");
    let exists = path.exists();
    Ok(Some(ShortcutsFile { path, exists }))
}

fn read_shortcuts(file_path: &Path) -> AppResult<Value> {
    let bytes = std::fs::read(file_path)
        .map_err(|err| AppError::io("Could not read Steam's shortcuts file", err))?;
    binvdf::parse(&bytes).map_err(|err| {
        AppError::unknown("Could not read Steam's shortcuts file").with_detail(err.to_string())
    })
}

fn write_shortcuts(file_path: &Path, data: &Value) -> AppResult<()> {
    let bytes = binvdf::write(data)?;
    // Write next to the target and rename over it: a crash or a full disk in
    // the middle of the write must not leave Steam with a truncated
    // shortcuts.vdf (`std::fs::rename` replaces the existing file on Windows
    // and Unix).
    let mut temp_name = file_path.as_os_str().to_owned();
    temp_name.push(".tmp");
    let temp_path = PathBuf::from(temp_name);
    std::fs::write(&temp_path, bytes)
        .map_err(|err| AppError::io("Could not save Steam's shortcuts file", err))?;
    std::fs::rename(&temp_path, file_path).map_err(|err| {
        let _ = std::fs::remove_file(&temp_path);
        AppError::io("Could not save Steam's shortcuts file", err)
    })
}

fn backup_path(file_path: &Path) -> PathBuf {
    let mut name = file_path.as_os_str().to_owned();
    name.push(".bak");
    PathBuf::from(name)
}

fn backup_shortcuts(file_path: &Path) -> AppResult<()> {
    std::fs::copy(file_path, backup_path(file_path))
        .map_err(|err| AppError::io("Could not back up Steam's shortcuts file", err))?;
    Ok(())
}

fn shortcuts_object(data: &Value) -> AppResult<&Vec<(String, Value)>> {
    data.get("shortcuts")
        .and_then(Value::as_object)
        .ok_or_else(|| {
            AppError::unknown("Steam's shortcuts file is missing its shortcuts list")
                .with_detail("the top-level \"shortcuts\" object is absent")
        })
}

fn empty_shortcuts_document() -> Value {
    Value::Object(vec![("shortcuts".to_owned(), Value::empty_object())])
}

fn find_index_by_app_id(shortcuts: &[(String, Value)], app_id: u32) -> Option<usize> {
    shortcuts
        .iter()
        .position(|(_, shortcut)| shortcut.get("appid").and_then(Value::as_u32) == Some(app_id))
}

fn shortcut_value(input: &AddSteamShortcutInput, app_id: u32) -> Value {
    let icon = input
        .icon_path
        .as_ref()
        .map(|path| quote_if_needed(&path.to_string_lossy()))
        .unwrap_or_default();
    Value::Object(vec![
        ("appid".to_owned(), Value::Int(app_id as i32)),
        ("AppName".to_owned(), Value::String(input.app_name.clone())),
        ("exe".to_owned(), Value::String(quote_if_needed(&input.exe))),
        (
            "StartDir".to_owned(),
            Value::String(quote_if_needed(&input.start_dir)),
        ),
        ("icon".to_owned(), Value::String(icon)),
        ("ShortcutPath".to_owned(), Value::String(String::new())),
        ("LaunchOptions".to_owned(), Value::String(String::new())),
        ("IsHidden".to_owned(), Value::Int(0)),
        ("AllowDesktopConfig".to_owned(), Value::Int(1)),
        ("AllowOverlay".to_owned(), Value::Int(1)),
        ("OpenVR".to_owned(), Value::Int(0)),
        ("Devkit".to_owned(), Value::Int(0)),
        ("DevkitGameID".to_owned(), Value::String(String::new())),
        ("DevkitOverrideAppID".to_owned(), Value::Int(0)),
        ("LastPlayTime".to_owned(), Value::Int(0)),
        ("tags".to_owned(), Value::empty_object()),
    ])
}

/// App ids of every shortcut for the most recently used Steam account. Best
/// effort: any problem is treated as "no shortcuts", like the Electron build.
pub fn list_shortcut_app_ids(platform: Platform, home: &Path) -> HashSet<u32> {
    let mut ids = HashSet::new();
    let Ok(Some(resolved)) = resolve_shortcuts_file(platform, home) else {
        return ids;
    };
    if !resolved.exists {
        return ids;
    }
    let Ok(data) = read_shortcuts(&resolved.path) else {
        return ids;
    };
    if let Some(shortcuts) = data.get("shortcuts").and_then(Value::as_object) {
        for (_, shortcut) in shortcuts {
            if let Some(app_id) = shortcut.get("appid").and_then(Value::as_u32) {
                ids.insert(app_id);
            }
        }
    }
    ids
}

/// Adds a shortcut to `shortcuts.vdf` (backing up the original file) and
/// returns the path of the edited file.
pub fn add_shortcut(
    platform: Platform,
    home: &Path,
    input: AddSteamShortcutInput,
) -> AppResult<String> {
    if is_steam_running(platform) {
        return Err(AppError::new(
            ErrorCode::SteamRunning,
            STEAM_RUNNING_MESSAGE,
        ));
    }
    let resolved = resolve_shortcuts_file(platform, home)?
        .ok_or_else(|| AppError::new(ErrorCode::SteamNotFound, STEAM_NOT_FOUND_MESSAGE))?;

    let app_id = steam_shortcut_app_id(&input.exe, &input.app_name);

    // Fast path: if the existing file already contains the computed app id,
    // report it before touching anything.
    let mut data = if resolved.exists {
        let existing = read_shortcuts(&resolved.path)?;
        if find_index_by_app_id(shortcuts_object(&existing)?, app_id).is_some() {
            return Err(AppError::new(
                ErrorCode::AlreadyExists,
                format!("{} is already in your Steam library.", input.app_name),
            ));
        }
        existing
    } else {
        empty_shortcuts_document()
    };

    if let Some(parent) = resolved.path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| AppError::io("Could not create Steam's config folder", err))?;
    }

    let new_value = shortcut_value(&input, app_id);
    let shortcuts = data
        .get_mut("shortcuts")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| AppError::unknown("Steam's shortcuts file is missing its shortcuts list"))?;
    // steam-shortcut-editor parses the numeric-keyed object into an array and
    // pushes at its end, so the new index is one past the highest existing key.
    let next_index = shortcuts
        .iter()
        .filter_map(|(key, _)| key.parse::<u64>().ok())
        .max()
        .map(|highest| highest + 1)
        .unwrap_or(0);
    shortcuts.push((next_index.to_string(), new_value));

    if resolved.exists {
        backup_shortcuts(&resolved.path)?;
    }
    write_shortcuts(&resolved.path, &data)?;
    Ok(resolved.path.to_string_lossy().into_owned())
}

/// Removes a shortcut from `shortcuts.vdf`. Missing Steam, a missing file or a
/// missing entry are all no-ops, exactly like the Electron implementation.
pub fn remove_shortcut(
    platform: Platform,
    home: &Path,
    app_name: &str,
    exe: &str,
) -> AppResult<()> {
    if is_steam_running(platform) {
        return Err(AppError::new(
            ErrorCode::SteamRunning,
            STEAM_RUNNING_MESSAGE,
        ));
    }
    let Some(resolved) = resolve_shortcuts_file(platform, home)? else {
        return Ok(());
    };
    if !resolved.exists {
        return Ok(());
    }
    let mut data = read_shortcuts(&resolved.path)?;
    let app_id = steam_shortcut_app_id(exe, app_name);
    let shortcuts = data
        .get_mut("shortcuts")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| AppError::unknown("Steam's shortcuts file is missing its shortcuts list"))?;
    let Some(index) = find_index_by_app_id(shortcuts, app_id) else {
        return Ok(());
    };
    shortcuts.remove(index);
    backup_shortcuts(&resolved.path)?;
    write_shortcuts(&resolved.path, &data)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc32_matches_the_standard_check_value() {
        // CRC-32/IEEE of "123456789" is 0xCBF43926.
        assert_eq!(crc32("123456789"), 0xCBF4_3926);
    }

    #[test]
    fn shortcut_app_id_matches_the_typescript_implementation() {
        // Values computed with the Electron `steamShortcuts.ts` algorithm.
        assert_eq!(
            steam_shortcut_app_id(
                "C:\\Games\\Ship of Harkinian\\2s2h.exe",
                "2 Ship 2 Harkinian"
            ),
            2_939_126_376
        );
        assert_eq!(
            steam_shortcut_app_id(
                "/home/user/.local/share/Portyoshka/lighthouse/lighthouse",
                "Lighthouse"
            ),
            2_353_620_419
        );
        // Non-ASCII names hash UTF-16 code units, matching JS charCodeAt.
        assert_eq!(
            steam_shortcut_app_id("C:\\Games\\Pokémon\\gen1recomp.exe", "Pokémon Gen1Recomp"),
            2_860_354_032
        );
    }

    #[test]
    fn quotes_values_containing_whitespace() {
        assert_eq!(quote_if_needed("game.exe"), "game.exe");
        assert_eq!(
            quote_if_needed("C:\\Program Files\\Game"),
            "\"C:\\Program Files\\Game\""
        );
    }

    #[test]
    fn shortcut_value_uses_the_steam_field_layout() {
        let input = AddSteamShortcutInput {
            app_name: "My Game".to_owned(),
            exe: "C:\\Games\\My Game\\game.exe".to_owned(),
            start_dir: "C:\\Games\\My Game".to_owned(),
            icon_path: Some(PathBuf::from("C:\\Icons\\game.png")),
        };
        let app_id = steam_shortcut_app_id(&input.exe, &input.app_name);
        let value = shortcut_value(&input, app_id);
        assert_eq!(value.get("appid").and_then(Value::as_u32), Some(app_id));
        assert_eq!(
            value.get("AppName").and_then(Value::as_str),
            Some("My Game")
        );
        assert_eq!(
            value.get("exe").and_then(Value::as_str),
            Some("\"C:\\Games\\My Game\\game.exe\"")
        );
        assert_eq!(
            value.get("icon").and_then(Value::as_str),
            Some("C:\\Icons\\game.png")
        );
        assert_eq!(value.get("AllowOverlay").and_then(Value::as_i32), Some(1));
        assert_eq!(value.get("IsHidden").and_then(Value::as_i32), Some(0));
        assert_eq!(value.get("LaunchOptions").and_then(Value::as_str), Some(""));
        assert!(value.get("tags").and_then(Value::as_object).is_some());
    }

    #[test]
    fn empty_shortcut_document_matches_steams_byte_layout() {
        // A brand-new Steam account's shortcuts.vdf is exactly 13 bytes:
        // 0x00 "shortcuts" 0x00, end of the (empty) shortcuts object, end of root.
        let expected: &[u8] = b"\x00shortcuts\x00\x08\x08";
        let bytes = binvdf::write(&empty_shortcuts_document()).expect("write");
        assert_eq!(bytes, expected);
        let parsed = binvdf::parse(expected).expect("Steam's empty file parses");
        assert_eq!(
            parsed
                .get("shortcuts")
                .and_then(Value::as_object)
                .map(|shortcuts| shortcuts.len()),
            Some(0)
        );
    }

    #[test]
    fn writes_and_reads_a_shortcuts_document() {
        let mut document = empty_shortcuts_document();
        let input = AddSteamShortcutInput {
            app_name: "My Game".to_owned(),
            exe: "C:\\Games\\My Game\\game.exe".to_owned(),
            start_dir: "C:\\Games\\My Game".to_owned(),
            icon_path: None,
        };
        let app_id = steam_shortcut_app_id(&input.exe, &input.app_name);
        {
            let shortcuts = document
                .get_mut("shortcuts")
                .and_then(Value::as_object_mut)
                .expect("shortcuts");
            shortcuts.push(("0".to_owned(), shortcut_value(&input, app_id)));
        }
        let bytes = binvdf::write(&document).expect("write");
        let reparsed = binvdf::parse(&bytes).expect("parse");
        let shortcuts = shortcuts_object(&reparsed).expect("shortcuts");
        assert_eq!(shortcuts.len(), 1);
        assert_eq!(find_index_by_app_id(shortcuts, app_id), Some(0));
    }

    struct TempHome {
        path: PathBuf,
    }

    impl TempHome {
        fn new(label: &str) -> Self {
            static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let counter = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "portyoshka-steam-test-{}-{label}-{counter}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).expect("temp home");
            Self { path }
        }
    }

    impl Drop for TempHome {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn fake_linux_home(home: &Path) -> PathBuf {
        let config_dir = home
            .join(".local")
            .join("share")
            .join("Steam")
            .join("userdata")
            .join("12345678")
            .join("config");
        std::fs::create_dir_all(&config_dir).expect("fake steam account");
        config_dir
    }

    fn sample_input() -> AddSteamShortcutInput {
        AddSteamShortcutInput {
            app_name: "My Game".to_owned(),
            exe: "/opt/games/my-game/run.sh".to_owned(),
            start_dir: "/opt/games/my-game".to_owned(),
            icon_path: None,
        }
    }

    #[test]
    fn add_then_remove_shortcut_round_trip() {
        // The Linux probe reads /proc; skip if a real Steam client is running.
        if is_steam_running(Platform::Linux) {
            return;
        }
        let home = TempHome::new("shortcuts");
        let config_dir = fake_linux_home(&home.path);
        let file_path = config_dir.join("shortcuts.vdf");
        assert!(!file_path.exists());

        let returned = add_shortcut(Platform::Linux, &home.path, sample_input()).expect("add");
        assert_eq!(PathBuf::from(returned), file_path);
        assert!(!backup_path(&file_path).exists());

        let app_id = steam_shortcut_app_id("/opt/games/my-game/run.sh", "My Game");
        let ids = list_shortcut_app_ids(Platform::Linux, &home.path);
        assert!(ids.contains(&app_id));

        // Adding the same shortcut again is rejected with ALREADY_EXISTS.
        let duplicate = add_shortcut(Platform::Linux, &home.path, sample_input());
        assert_eq!(
            duplicate.expect_err("duplicate").code(),
            ErrorCode::AlreadyExists
        );

        // Adding a second, different shortcut keeps the first and backs up.
        let mut other = sample_input();
        other.app_name = "My Game 2".to_owned();
        other.exe = "/opt/games/my-game/run2.sh".to_owned();
        add_shortcut(Platform::Linux, &home.path, other).expect("add second");
        assert!(backup_path(&file_path).exists());
        assert_eq!(list_shortcut_app_ids(Platform::Linux, &home.path).len(), 2);

        remove_shortcut(
            Platform::Linux,
            &home.path,
            "My Game",
            "/opt/games/my-game/run.sh",
        )
        .expect("remove");
        let remaining = list_shortcut_app_ids(Platform::Linux, &home.path);
        assert!(!remaining.contains(&app_id));
        assert_eq!(remaining.len(), 1);

        // Removing an unknown shortcut is a no-op.
        remove_shortcut(
            Platform::Linux,
            &home.path,
            "My Game",
            "/opt/games/my-game/run.sh",
        )
        .expect("remove missing entry");
    }

    #[test]
    fn remove_is_a_noop_without_a_steam_install() {
        if is_steam_running(Platform::Linux) {
            return;
        }
        let home = TempHome::new("no-steam");
        remove_shortcut(Platform::Linux, &home.path, "My Game", "/opt/game").expect("no-op");
        assert!(list_shortcut_app_ids(Platform::Linux, &home.path).is_empty());
    }

    #[test]
    fn add_shortcut_reports_a_missing_steam_install() {
        if is_steam_running(Platform::Linux) {
            return;
        }
        let home = TempHome::new("steam-missing");
        let error = add_shortcut(Platform::Linux, &home.path, sample_input()).expect_err("missing");
        assert_eq!(error.code(), ErrorCode::SteamNotFound);
    }
}
