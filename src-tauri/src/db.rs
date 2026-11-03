//! SQLite persistence. Schema and migration order match the Electron build
//! (`src/main/db/index.ts` on `main`) so an existing database is reused as-is.

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::Connection;
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::error::{AppError, AppResult};
use crate::models::{InstalledPort, RomRecord};

pub const MIGRATIONS: &[&str] = &[
    "
    CREATE TABLE IF NOT EXISTS settings (
      key TEXT PRIMARY KEY,
      value TEXT NOT NULL
    );
    ",
    "
    CREATE TABLE IF NOT EXISTS ports (
      id TEXT PRIMARY KEY,
      version TEXT NOT NULL,
      install_path TEXT NOT NULL,
      executable_path TEXT NOT NULL,
      updated_at INTEGER NOT NULL
    );
    ",
    "
    CREATE TABLE IF NOT EXISTS roms (
      sha1 TEXT PRIMARY KEY,
      md5 TEXT NOT NULL,
      source_path TEXT NOT NULL,
      cached_path TEXT NOT NULL,
      extension TEXT NOT NULL,
      size INTEGER NOT NULL,
      validated_at INTEGER NOT NULL
    );
    ",
    "
    CREATE TABLE IF NOT EXISTS port_roms (
      port_id TEXT PRIMARY KEY,
      rom_sha1 TEXT NOT NULL REFERENCES roms(sha1)
    );
    ",
    "
    CREATE TABLE IF NOT EXISTS playtime (
      port_id TEXT PRIMARY KEY,
      total_ms INTEGER NOT NULL DEFAULT 0,
      last_played_at INTEGER NOT NULL DEFAULT 0
    );
    ",
];

#[derive(Debug, Clone, Copy, Default)]
pub struct PlaytimeStats {
    pub total_ms: i64,
    pub last_played_at: i64,
}

pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    pub fn open(db_file: &Path) -> AppResult<Self> {
        if let Some(parent) = db_file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(db_file)?;
        conn.execute_batch("PRAGMA journal_mode = WAL;")?;
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        for migration in MIGRATIONS {
            conn.execute_batch(migration)?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        // A poisoned mutex only means some thread panicked while holding the
        // connection; SQLite itself is consistent, so recover instead of
        // bricking every IPC call.
        self.conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    // ---- settings -----------------------------------------------------

    pub fn get_setting(&self, key: &str) -> Option<String> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare("SELECT value FROM settings WHERE key = ?")
            .ok()?;
        stmt.query_row([key], |row| row.get::<_, String>(0)).ok()
    }

    pub fn set_setting(&self, key: &str, value: &str) {
        let conn = self.lock();
        let _ = conn.execute(
            "INSERT INTO settings (key, value) VALUES (?, ?) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        );
    }

    pub fn list_settings_by_prefix(&self, prefix: &str) -> Vec<(String, String)> {
        let conn = self.lock();
        let mut stmt = match conn.prepare("SELECT key, value FROM settings WHERE key LIKE ?") {
            Ok(stmt) => stmt,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([format!("{prefix}%")], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        });
        match rows {
            Ok(rows) => rows.filter_map(|row| row.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn get_json<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let raw = self.get_setting(key)?;
        serde_json::from_str(&raw).ok()
    }

    pub fn set_json<T: Serialize>(&self, key: &str, value: &T) {
        if let Ok(raw) = serde_json::to_string(value) {
            self.set_setting(key, &raw);
        }
    }

    // ---- installed ports ----------------------------------------------

    pub fn upsert_installed(&self, port: &InstalledPort) -> AppResult<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO ports (id, version, install_path, executable_path, updated_at)
             VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               version = excluded.version,
               install_path = excluded.install_path,
               executable_path = excluded.executable_path,
               updated_at = excluded.updated_at",
            rusqlite::params![
                port.id,
                port.version,
                port.install_path,
                port.executable_path,
                port.updated_at
            ],
        )
        .map(|_| ())
        .map_err(|err| db_write_error("install records", err))
    }

    pub fn get_installed(&self, id: &str) -> Option<InstalledPort> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM ports WHERE id = ?").ok()?;
        stmt.query_row([id], |row| {
            Ok(InstalledPort {
                id: row.get("id")?,
                version: row.get("version")?,
                install_path: row.get("install_path")?,
                executable_path: row.get("executable_path")?,
                updated_at: row.get("updated_at")?,
            })
        })
        .ok()
    }

    pub fn list_installed(&self) -> Vec<InstalledPort> {
        let conn = self.lock();
        let mut stmt = match conn.prepare("SELECT * FROM ports ORDER BY id") {
            Ok(stmt) => stmt,
            Err(_) => return Vec::new(),
        };
        let rows = stmt.query_map([], |row| {
            Ok(InstalledPort {
                id: row.get("id")?,
                version: row.get("version")?,
                install_path: row.get("install_path")?,
                executable_path: row.get("executable_path")?,
                updated_at: row.get("updated_at")?,
            })
        });
        match rows {
            Ok(rows) => rows.filter_map(|row| row.ok()).collect(),
            Err(_) => Vec::new(),
        }
    }

    pub fn remove_installed(&self, id: &str) -> AppResult<()> {
        let conn = self.lock();
        conn.execute("DELETE FROM ports WHERE id = ?", [id])
            .map(|_| ())
            .map_err(|err| db_write_error("install records", err))
    }

    // ---- roms ----------------------------------------------------------

    pub fn get_rom_by_sha1(&self, sha1: &str) -> Option<RomRecord> {
        let conn = self.lock();
        let mut stmt = conn.prepare("SELECT * FROM roms WHERE sha1 = ?").ok()?;
        stmt.query_row([sha1], row_from_rom).ok()
    }

    pub fn insert_rom(&self, rom: &RomRecord) -> AppResult<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT OR IGNORE INTO roms (sha1, md5, source_path, cached_path, extension, size, validated_at)
             VALUES (?, ?, ?, ?, ?, ?, ?)",
            rusqlite::params![
                rom.sha1,
                rom.md5,
                rom.source_path,
                rom.cached_path,
                rom.extension,
                rom.size as i64,
                rom.validated_at
            ],
        )
        .map(|_| ())
        .map_err(|err| db_write_error("ROM records", err))
    }

    pub fn link_port_rom(&self, port_id: &str, sha1: &str) -> AppResult<()> {
        let conn = self.lock();
        conn.execute(
            "INSERT INTO port_roms (port_id, rom_sha1) VALUES (?, ?)
             ON CONFLICT(port_id) DO UPDATE SET rom_sha1 = excluded.rom_sha1",
            rusqlite::params![port_id, sha1],
        )
        .map(|_| ())
        .map_err(|err| db_write_error("ROM link", err))
    }

    pub fn get_linked_rom(&self, port_id: &str) -> Option<RomRecord> {
        let conn = self.lock();
        let mut stmt = conn
            .prepare("SELECT r.* FROM roms r JOIN port_roms pr ON pr.rom_sha1 = r.sha1 WHERE pr.port_id = ?")
            .ok()?;
        stmt.query_row([port_id], row_from_rom).ok()
    }

    pub fn unlink_port_rom(&self, port_id: &str) -> AppResult<()> {
        let conn = self.lock();
        conn.execute("DELETE FROM port_roms WHERE port_id = ?", [port_id])
            .map(|_| ())
            .map_err(|err| db_write_error("ROM link", err))
    }

    // ---- playtime ------------------------------------------------------

    pub fn get_playtime(&self, port_id: &str) -> PlaytimeStats {
        let conn = self.lock();
        let mut stmt =
            match conn.prepare("SELECT total_ms, last_played_at FROM playtime WHERE port_id = ?") {
                Ok(stmt) => stmt,
                Err(_) => return PlaytimeStats::default(),
            };
        stmt.query_row([port_id], |row| {
            Ok(PlaytimeStats {
                total_ms: row.get(0)?,
                last_played_at: row.get(1)?,
            })
        })
        .unwrap_or_default()
    }

    pub fn add_playtime_session(&self, port_id: &str, ms: i64) {
        let now = now_ms();
        let conn = self.lock();
        let _ = conn.execute(
            "INSERT INTO playtime (port_id, total_ms, last_played_at) VALUES (?, ?, ?)
             ON CONFLICT(port_id) DO UPDATE SET
               total_ms = total_ms + excluded.total_ms,
               last_played_at = excluded.last_played_at",
            rusqlite::params![port_id, ms, now],
        );
    }
}

fn db_write_error(what: &str, err: rusqlite::Error) -> AppError {
    AppError::unknown(format!("Could not save the {what} in the database"))
        .with_detail(err.to_string())
}

fn row_from_rom(row: &rusqlite::Row<'_>) -> rusqlite::Result<RomRecord> {
    Ok(RomRecord {
        sha1: row.get("sha1")?,
        md5: row.get("md5")?,
        source_path: row.get("source_path")?,
        cached_path: row.get("cached_path")?,
        extension: row.get("extension")?,
        size: row.get::<_, i64>("size")?.max(0) as u64,
        validated_at: row.get("validated_at")?,
    })
}

/// Milliseconds since the Unix epoch, matching JavaScript's `Date.now()`.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
