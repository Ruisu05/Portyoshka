//! Game process launcher. Port of `src/main/services/launcher.ts`.
//!
//! The launcher validates that a port can start (installed, executable present,
//! ROM attached), stages the ROM according to `port.rom.handling`, spawns the
//! executable detached with piped stdout/stderr, forwards output/exit events to
//! the renderer, accounts playtime and stops the whole process tree again.
//! Linux AppImage builds that fail on FUSE are relaunched once in
//! `APPIMAGE_EXTRACT_AND_RUN=1` mode.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Command;

use crate::db::Db;
use crate::error::{AppError, AppResult, ErrorCode};
use crate::models::{
    LibraryEntry, MainEvent, OutputStream, Platform, PortConfig, RomHandling, RomRecord,
};
use crate::services::hashes::hash_file;

/// A single session adds at most one day of playtime (same cap as Electron).
const MAX_SESSION_MS: i64 = 24 * 60 * 60 * 1000;
/// How many bytes of stderr are kept for the AppImage/FUSE probe.
const STDERR_TAIL_LIMIT: usize = 4096;
/// How long the stderr reader gets to drain before the exit is dispatched.
const STDERR_DRAIN_GRACE: Duration = Duration::from_millis(200);
/// Unix: SIGTERM is escalated to SIGKILL after this long.
#[cfg(unix)]
const SIGKILL_AFTER: Duration = Duration::from_secs(3);

/// Tracks game processes launched by Portyoshka so the UI can show "Running"
/// and stop them again.
pub struct LaunchManager {
    app: AppHandle,
    db: Arc<Db>,
    platform: Platform,
    running: Mutex<HashMap<String, Arc<RunningProcess>>>,
}

/// How a child process ended. `signal` is only ever set on Unix.
#[derive(Debug, Clone, Copy)]
struct ExitInfo {
    code: Option<i32>,
    signal: Option<i32>,
}

/// One launched process. The child handle itself is owned by the exit watcher;
/// everything else that must outlive it (pid for signalling, stderr tail for
/// the FUSE fallback, flags) lives here and is shared with the reader tasks.
struct RunningProcess {
    pid: u32,
    stop_initiated: AtomicBool,
    stop_signal_sent: AtomicBool,
    stderr_tail: Mutex<String>,
    started_at: Instant,
    /// Set as soon as the process has been reaped, before the exit is emitted.
    exited: AtomicBool,
    exit_info: Mutex<Option<ExitInfo>>,
    /// Set exactly once by whoever takes responsibility for the exit.
    finalized: AtomicBool,
}

impl RunningProcess {
    fn new(pid: u32) -> Self {
        Self {
            pid,
            stop_initiated: AtomicBool::new(false),
            stop_signal_sent: AtomicBool::new(false),
            stderr_tail: Mutex::new(String::new()),
            started_at: Instant::now(),
            exited: AtomicBool::new(false),
            exit_info: Mutex::new(None),
            finalized: AtomicBool::new(false),
        }
    }

    fn is_stopped(&self) -> bool {
        self.stop_initiated.load(Ordering::SeqCst)
    }

    fn stderr_tail(&self) -> String {
        self.stderr_tail
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    fn record_stderr(&self, text: &str) {
        let mut tail = self
            .stderr_tail
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        append_tail(&mut tail, text);
    }

    fn elapsed_ms(&self) -> i64 {
        let elapsed = self
            .started_at
            .elapsed()
            .as_millis()
            .min(MAX_SESSION_MS as u128);
        elapsed as i64
    }

    fn cached_exit_info(&self) -> ExitInfo {
        self.exit_info
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .unwrap_or(ExitInfo {
                code: None,
                signal: None,
            })
    }
}

impl LaunchManager {
    pub fn new(app: AppHandle, db: Arc<Db>, platform: Platform) -> Self {
        Self {
            app,
            db,
            platform,
            running: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_running(&self, port_id: &str) -> bool {
        self.lock_running().contains_key(port_id)
    }

    /// Validates ROM/executable state, stages the ROM as configured and spawns
    /// the port executable with piped stdout/stderr.
    pub async fn launch(
        self: &Arc<Self>,
        port: &PortConfig,
        entry: &LibraryEntry,
    ) -> AppResult<()> {
        // A record can outlive its process when the exit task has not run yet
        // (or was never able to). Reap it so the button does not stay stuck on
        // "already running".
        let stale = {
            let running = self.lock_running();
            running.get(&port.id).cloned()
        };
        if let Some(record) = stale {
            if record.exited.load(Ordering::SeqCst) {
                let info = record.cached_exit_info();
                self.finalize_exit(&port.id, &record, info);
            } else {
                return Err(AppError::new(
                    ErrorCode::AlreadyRunning,
                    format!(
                        "{} is already running. If its window is gone, press Stop, then Play again.",
                        port.display_name
                    ),
                ));
            }
        }

        let Some(installed) = entry.installed.as_ref() else {
            return Err(AppError::new(
                ErrorCode::LaunchFailed,
                format!("{} is not installed", port.display_name),
            ));
        };
        if port.rom.required && !entry.rom_status.linked {
            return Err(AppError::new(
                ErrorCode::RomNotAttached,
                format!(
                    "{} needs a valid ROM before it can launch. Select your own dumped copy.",
                    port.display_name
                ),
            ));
        }

        let rom = if entry.rom_status.linked {
            entry.rom_status.rom.clone()
        } else {
            None
        };
        let install_path = PathBuf::from(&installed.install_path);
        let executable_path = PathBuf::from(&installed.executable_path);
        if !executable_path.exists() {
            return Err(AppError::new(
                ErrorCode::ExecutableMissing,
                format!(
                    "The executable is missing: {}. Reinstall the port to repair it.",
                    installed.executable_path
                ),
            ));
        }
        let exe_dir = executable_path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| install_path.clone());

        let mut args: Vec<String> = Vec::new();
        if let Some(rom) = rom.as_ref() {
            match port.rom.handling {
                RomHandling::NativeWizard => {
                    // Copy the ROM next to the executable under its original
                    // name; the game's own setup wizard only scans that folder.
                    // An empty source path degrades to the executable dir, like
                    // `path.join(exeDir, path.basename(''))` in Electron.
                    let target = match Path::new(&rom.source_path).file_name() {
                        Some(name) => exe_dir.join(name),
                        None => exe_dir.clone(),
                    };
                    self.ensure_rom_copy(rom, &target).await?;
                }
                RomHandling::CopyToWorkingDir => {
                    let target =
                        install_path.join(staged_rom_filename(rom, port.rom.filename.as_deref()));
                    self.ensure_rom_copy(rom, &target).await?;
                }
                RomHandling::CopyToExeDir => {
                    let target =
                        exe_dir.join(staged_rom_filename(rom, port.rom.filename.as_deref()));
                    self.ensure_rom_copy(rom, &target).await?;
                }
                RomHandling::CliArg => {
                    let template = port.rom.cli_arg.as_deref().unwrap_or("{rom}");
                    args = cli_args_for(template, &rom.cached_path);
                }
            }
        }

        self.spawn_child(&port.id, &executable_path, &args, &exe_dir, false)?;
        Ok(())
    }

    /// Copies the cached ROM to `target` unless an identical copy is there
    /// already (same sha1). A hash failure triggers a re-copy, like Electron.
    async fn ensure_rom_copy(&self, rom: &RomRecord, target: &Path) -> AppResult<()> {
        if target.exists() {
            if let Ok(existing) = hash_file(target).await {
                if existing.sha1 == rom.sha1 {
                    return Ok(());
                }
            }
        }
        let copied = async {
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            tokio::fs::copy(&rom.cached_path, target).await?;
            Ok::<(), std::io::Error>(())
        }
        .await;
        copied.map_err(|err| {
            AppError::new(
                ErrorCode::RomCopyFailed,
                "Could not stage the ROM next to the game",
            )
            .with_detail(err.to_string())
        })
    }

    fn spawn_child(
        self: &Arc<Self>,
        port_id: &str,
        executable: &Path,
        args: &[String],
        cwd: &Path,
        relaunched: bool,
    ) -> AppResult<()> {
        let mut command = Command::new(executable);
        command
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(false);
        if relaunched {
            command.env("APPIMAGE_EXTRACT_AND_RUN", "1");
        }
        // `detached: true` in the Electron build: own process group so the
        // whole tree can be signalled at once.
        #[cfg(unix)]
        command.process_group(0);
        #[cfg(windows)]
        {
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            command.creation_flags(CREATE_NEW_PROCESS_GROUP);
        }

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                // Report synchronously through the command result: the renderer
                // clears the port's log/exit state once `launch_start` resolves,
                // so an event emitted here would race with that reset and could
                // disappear.
                return Err(AppError::new(
                    ErrorCode::LaunchFailed,
                    format!(
                        "Could not start the game executable: {}",
                        executable.display()
                    ),
                )
                .with_detail(err.to_string()));
            }
        };

        let pid = child.id().unwrap_or(0);
        let stdout = child.stdout.take();
        let stderr = child.stderr.take();
        let record = Arc::new(RunningProcess::new(pid));
        {
            let mut running = self.lock_running();
            running.insert(port_id.to_string(), Arc::clone(&record));
        }

        let stdout_task = stdout.map(|pipe| {
            self.spawn_output_reader(
                port_id.to_string(),
                OutputStream::Stdout,
                pipe,
                Arc::clone(&record),
            )
        });
        let stderr_task = stderr.map(|pipe| {
            self.spawn_output_reader(
                port_id.to_string(),
                OutputStream::Stderr,
                pipe,
                Arc::clone(&record),
            )
        });

        let manager = Arc::clone(self);
        let port_id = port_id.to_string();
        let executable = executable.to_path_buf();
        let args = args.to_vec();
        let cwd = cwd.to_path_buf();
        let is_appimage = self.platform == Platform::Linux
            && executable
                .to_string_lossy()
                .to_ascii_lowercase()
                .ends_with(".appimage");

        tauri::async_runtime::spawn(async move {
            let info = exit_info(child.wait().await);
            *record
                .exit_info
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(info);
            record.exited.store(true, Ordering::SeqCst);

            // AppImage runtimes print the FUSE failure on stderr right before
            // exiting; give the reader a bounded moment to flush it before
            // probing.
            if is_appimage && !relaunched && info.code != Some(0) && !record.is_stopped() {
                let drain = async move {
                    if let Some(handle) = stderr_task {
                        let _ = handle.await;
                    }
                    if let Some(handle) = stdout_task {
                        let _ = handle.await;
                    }
                };
                let _ = tokio::time::timeout(STDERR_DRAIN_GRACE, drain).await;
            }

            // A concurrent `launch()` may have reaped this record already.
            if record.finalized.load(Ordering::SeqCst) {
                return;
            }
            let tail = record.stderr_tail();
            if should_relaunch_appimage(info, is_appimage, &tail, relaunched, record.is_stopped()) {
                if record.finalized.swap(true, Ordering::SeqCst) {
                    return;
                }
                manager.safe_emit(MainEvent::LaunchOutput {
                    port_id: port_id.clone(),
                    stream: OutputStream::Stderr,
                    data: "FUSE not available; relaunching the AppImage in extract-and-run mode.\n"
                        .to_string(),
                });
                manager.safe_emit(MainEvent::LaunchRestarted {
                    port_id: port_id.clone(),
                });
                manager.remove_if_same(&port_id, &record);
                if let Err(err) = manager.spawn_child(&port_id, &executable, &args, &cwd, true) {
                    // No command response to carry this error during a
                    // relaunch, so fall back to events.
                    manager.safe_emit(MainEvent::LaunchExit {
                        port_id: port_id.clone(),
                        code: None,
                        signal: None,
                        failed: true,
                    });
                    manager.safe_emit(MainEvent::LaunchOutput {
                        port_id: port_id.clone(),
                        stream: OutputStream::Stderr,
                        data: format!("Failed to start: {err}\n"),
                    });
                }
                return;
            }
            manager.finalize_exit(&port_id, &record, info);
        });

        Ok(())
    }

    fn spawn_output_reader(
        self: &Arc<Self>,
        port_id: String,
        stream: OutputStream,
        mut pipe: impl AsyncRead + Unpin + Send + 'static,
        record: Arc<RunningProcess>,
    ) -> tauri::async_runtime::JoinHandle<()> {
        let manager = Arc::clone(self);
        tauri::async_runtime::spawn(async move {
            let mut buffer = [0u8; 8192];
            loop {
                match pipe.read(&mut buffer).await {
                    Ok(0) => break,
                    Ok(read) => {
                        let text = String::from_utf8_lossy(&buffer[..read]).into_owned();
                        if stream == OutputStream::Stderr {
                            record.record_stderr(&text);
                        }
                        manager.safe_emit(MainEvent::LaunchOutput {
                            port_id: port_id.clone(),
                            stream,
                            data: text,
                        });
                    }
                    Err(_) => break,
                }
            }
        })
    }

    /// Removes `record` from the tracking map only when it is still the
    /// current record for that port.
    fn remove_if_same(&self, port_id: &str, record: &Arc<RunningProcess>) {
        let mut running = self.lock_running();
        if running
            .get(port_id)
            .is_some_and(|current| Arc::ptr_eq(current, record))
        {
            running.remove(port_id);
        }
    }

    /// Removes the record, accounts playtime and emits `launch-exit`. At most
    /// one of the exit watcher / stale-record reaper actually emits.
    fn finalize_exit(&self, port_id: &str, record: &Arc<RunningProcess>, info: ExitInfo) {
        if record.finalized.swap(true, Ordering::SeqCst) {
            return;
        }
        self.remove_if_same(port_id, record);

        let elapsed = record.elapsed_ms();
        if elapsed >= 1000 {
            // Playtime is best effort; never break the exit path.
            self.db.add_playtime_session(port_id, elapsed);
        }
        let signal = info
            .signal
            .and_then(|number| signal_name(number).map(str::to_string));
        self.safe_emit(MainEvent::LaunchExit {
            port_id: port_id.to_string(),
            code: info.code,
            signal,
            failed: !record.is_stopped() && info.code != Some(0),
        });
    }

    /// Stops a running port, including child processes.
    pub fn stop(&self, port_id: &str) {
        let record = {
            let running = self.lock_running();
            running.get(port_id).cloned()
        };
        let Some(record) = record else {
            return;
        };
        record.stop_initiated.store(true, Ordering::SeqCst);
        if record.exited.load(Ordering::SeqCst) {
            return;
        }
        // Guard against a double Stop press signalling twice.
        if record.stop_signal_sent.swap(true, Ordering::SeqCst) {
            return;
        }
        let pid = record.pid;
        // A zero pid would make the Unix `killpg(0, ...)` path signal our own
        // process group; the pid is always set right after a successful spawn,
        // but never risk it.
        if pid == 0 {
            return;
        }
        #[cfg(unix)]
        {
            // Snapshot descendants *before* signalling: AppImage runtimes fork
            // the payload into a new session/process group, and once the direct
            // child dies those children are reparented somewhere `killpg` can no
            // longer reach. The Electron implementation collects descendant pids
            // first for exactly this reason.
            let descendants = descendant_pids(pid);
            signal_process_group(pid, libc::SIGTERM);
            for descendant in &descendants {
                signal_pid(*descendant, libc::SIGTERM);
            }
            let record = Arc::clone(&record);
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(SIGKILL_AFTER).await;
                // The direct child may have exited on SIGTERM while a
                // reparented descendant ignored it, so escalate on either.
                let child_alive = !record.exited.load(Ordering::SeqCst);
                let descendants_alive = descendants.iter().any(|pid| process_alive(*pid));
                if !child_alive && !descendants_alive {
                    return;
                }
                signal_process_group(record.pid, libc::SIGKILL);
                for descendant in &descendants {
                    signal_pid(*descendant, libc::SIGKILL);
                }
            });
        }
        #[cfg(windows)]
        {
            kill_process_tree(pid);
        }
    }

    fn safe_emit(&self, event: MainEvent) {
        // The window may be gone; there is nothing useful to do about it.
        let _ = self.app.emit("portyoshka:event", event);
    }

    fn lock_running(&self) -> MutexGuard<'_, HashMap<String, Arc<RunningProcess>>> {
        self.running
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Maps a Unix wait status into the pieces the renderer needs.
fn exit_info(status: std::io::Result<std::process::ExitStatus>) -> ExitInfo {
    let Ok(status) = status else {
        return ExitInfo {
            code: None,
            signal: None,
        };
    };
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        ExitInfo {
            code: status.code(),
            signal: status.signal(),
        }
    }
    #[cfg(not(unix))]
    {
        ExitInfo {
            code: status.code(),
            signal: None,
        }
    }
}

/// Maps a POSIX signal number to the name Node reports in `signalCode`.
fn signal_name(signal: i32) -> Option<&'static str> {
    let name = match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        5 => "SIGTRAP",
        6 => "SIGABRT",
        7 => "SIGBUS",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        _ => {
            // SIGUSR1/SIGUSR2 differ between the BSDs and Linux.
            if cfg!(any(target_os = "linux", target_os = "android")) {
                if signal == 10 {
                    return Some("SIGUSR1");
                }
                if signal == 12 {
                    return Some("SIGUSR2");
                }
            }
            if cfg!(any(
                target_os = "macos",
                target_os = "ios",
                target_os = "freebsd"
            )) {
                if signal == 30 {
                    return Some("SIGUSR1");
                }
                if signal == 31 {
                    return Some("SIGUSR2");
                }
            }
            return None;
        }
    };
    Some(name)
}

/// Case-insensitive stand-in for
/// `/error loading libfuse\.so|libfuse\.so\.\d+: cannot open shared object/i`.
fn looks_like_fuse_error(stderr_tail: &str) -> bool {
    let text = stderr_tail.to_ascii_lowercase();
    if text.contains("error loading libfuse.so") {
        return true;
    }
    let marker = "libfuse.so.";
    let mut search_from = 0;
    while let Some(offset) = text[search_from..].find(marker) {
        let after = search_from + offset + marker.len();
        let digits = text[after..]
            .bytes()
            .take_while(|byte| byte.is_ascii_digit())
            .count();
        if digits > 0 && text[after + digits..].starts_with(": cannot open shared object") {
            return true;
        }
        search_from = after;
    }
    false
}

/// Decision helper for the AppImage FUSE fallback, mirroring the Electron
/// condition `code !== 0 && isAppImage && FUSE_ERROR_PATTERN.test(tail) &&
/// !relaunched && !stopInitiated`.
fn should_relaunch_appimage(
    info: ExitInfo,
    is_appimage: bool,
    stderr_tail: &str,
    relaunched: bool,
    stop_initiated: bool,
) -> bool {
    info.code != Some(0)
        && is_appimage
        && !relaunched
        && !stop_initiated
        && looks_like_fuse_error(stderr_tail)
}

/// Basename to copy the ROM under for the copy-to-*-dir strategies.
fn staged_rom_filename(rom: &RomRecord, configured: Option<&str>) -> String {
    match configured {
        Some(filename) => filename.to_string(),
        None => format!("{}{}", rom.sha1, rom.extension),
    }
}

/// Splits the `cliArg` template on whitespace and substitutes `{rom}` with the
/// cached ROM path (first occurrence only, like the Electron `String#replace`).
fn cli_args_for(template: &str, cached_rom_path: &str) -> Vec<String> {
    template
        .split_whitespace()
        .map(|piece| piece.replacen("{rom}", cached_rom_path, 1))
        .collect()
}

/// Appends `text` and keeps only the trailing [`STDERR_TAIL_LIMIT`] bytes,
/// without splitting a UTF-8 character.
fn append_tail(tail: &mut String, text: &str) {
    tail.push_str(text);
    if tail.len() > STDERR_TAIL_LIMIT {
        let mut cut = tail.len() - STDERR_TAIL_LIMIT;
        while cut < tail.len() && !tail.is_char_boundary(cut) {
            cut += 1;
        }
        tail.drain(..cut);
    }
}

/// Signals the child's process group (the child leads its own group because of
/// `process_group(0)`), falling back to the direct pid when no group exists.
#[cfg(unix)]
fn signal_process_group(pid: u32, signal: i32) {
    let sent = unsafe { libc::killpg(pid as libc::pid_t, signal as libc::c_int) };
    if sent != 0 {
        unsafe {
            libc::kill(pid as libc::pid_t, signal as libc::c_int);
        }
    }
}

/// Signals a single pid, refusing pids that could hit our own process.
#[cfg(unix)]
fn signal_pid(pid: u32, signal: i32) {
    if pid <= 1 || pid == std::process::id() {
        return;
    }
    unsafe {
        libc::kill(pid as libc::pid_t, signal as libc::c_int);
    }
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    if pid <= 1 || pid == std::process::id() {
        return false;
    }
    unsafe { libc::kill(pid as libc::pid_t, 0) == 0 }
}

/// Descendant pids read from `/proc` (Linux). The Electron implementation did
/// the same before signalling; on macOS `/proc` doesn't exist and it also got an
/// empty list, so the process-group signal remains the fallback there.
#[cfg(target_os = "linux")]
fn descendant_pids(root_pid: u32) -> Vec<u32> {
    use std::collections::HashMap;

    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_string_lossy().parse::<u32>().ok() else {
            continue;
        };
        let Ok(stat) = std::fs::read_to_string(entry.path().join("stat")) else {
            continue;
        };
        let Some(ppid) = parse_stat_ppid(&stat) else {
            continue;
        };
        children.entry(ppid).or_default().push(pid);
    }

    let mut descendants = Vec::new();
    let mut stack = vec![root_pid];
    while let Some(parent) = stack.pop() {
        if let Some(children) = children.get(&parent) {
            for child in children {
                if !descendants.contains(child) {
                    descendants.push(*child);
                    stack.push(*child);
                }
            }
        }
    }
    descendants
}

#[cfg(all(unix, not(target_os = "linux")))]
fn descendant_pids(_root_pid: u32) -> Vec<u32> {
    Vec::new()
}

/// Extracts the parent pid from `/proc/<pid>/stat`. The `comm` field is wrapped
/// in parentheses and may itself contain spaces and parentheses, so the field
/// after the *last* `)` is the state, followed by the ppid.
#[cfg(any(target_os = "linux", test))]
fn parse_stat_ppid(stat: &str) -> Option<u32> {
    let close = stat.rfind(')')?;
    stat[close + 1..].split_whitespace().nth(1)?.parse().ok()
}

/// Windows equivalent of the Electron `taskkill /PID <pid> /T /F` stop.
#[cfg(windows)]
fn kill_process_tree(pid: u32) {
    // `/T` walks the descendant tree, `/F` force-terminates. Fire and forget so
    // the IPC command never blocks on it. `hidden_command` keeps the console
    // window that taskkill would otherwise briefly open from flashing.
    let _ = crate::process::hidden_command("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exited_with(code: Option<i32>) -> ExitInfo {
        ExitInfo { code, signal: None }
    }

    #[test]
    fn launch_manager_is_send_and_sync() {
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<LaunchManager>();
    }

    #[test]
    fn fuse_pattern_matches_both_reference_forms() {
        assert!(looks_like_fuse_error(
            "error loading libfuse.so.2: cannot open shared object file: No such file or directory"
        ));
        assert!(looks_like_fuse_error(
            "dlopen(): error loading libfuse.so.2\nAppImages require FUSE to run."
        ));
        assert!(looks_like_fuse_error(
            "libfuse.so.2: cannot open shared object file: No such file or directory"
        ));
    }

    #[test]
    fn fuse_pattern_is_case_insensitive() {
        assert!(looks_like_fuse_error("ERROR LOADING LIBFUSE.SO"));
        assert!(looks_like_fuse_error(
            "LibFuse.So.3: Cannot Open Shared Object"
        ));
    }

    #[test]
    fn fuse_pattern_rejects_unrelated_stderr() {
        assert!(!looks_like_fuse_error(""));
        assert!(!looks_like_fuse_error("Segmentation fault (core dumped)"));
        assert!(!looks_like_fuse_error(
            "libfuse.so. cannot open shared object"
        ));
        assert!(!looks_like_fuse_error(
            "libfuse.so.x: cannot open shared object"
        ));
        assert!(!looks_like_fuse_error("error loading fusion"));
    }

    #[test]
    fn appimage_relaunch_decision_matches_electron() {
        let fuse = "error loading libfuse.so.2: cannot open shared object file";
        assert!(should_relaunch_appimage(
            exited_with(Some(1)),
            true,
            fuse,
            false,
            false
        ));
        // Signal deaths report no exit code; `null !== 0` is truthy in JS.
        assert!(should_relaunch_appimage(
            exited_with(None),
            true,
            fuse,
            false,
            false
        ));
        // A clean exit, a non-AppImage executable, an already relaunched run or
        // a user-initiated stop are never relaunched.
        assert!(!should_relaunch_appimage(
            exited_with(Some(0)),
            true,
            fuse,
            false,
            false
        ));
        assert!(!should_relaunch_appimage(
            exited_with(Some(1)),
            false,
            fuse,
            false,
            false
        ));
        assert!(!should_relaunch_appimage(
            exited_with(Some(1)),
            true,
            fuse,
            true,
            false
        ));
        assert!(!should_relaunch_appimage(
            exited_with(Some(1)),
            true,
            fuse,
            false,
            true
        ));
        assert!(!should_relaunch_appimage(
            exited_with(Some(1)),
            true,
            "no fuse here",
            false,
            false
        ));
    }

    #[test]
    fn signal_names_match_the_node_contract() {
        assert_eq!(signal_name(15), Some("SIGTERM"));
        assert_eq!(signal_name(9), Some("SIGKILL"));
        assert_eq!(signal_name(2), Some("SIGINT"));
        assert_eq!(signal_name(11), Some("SIGSEGV"));
        assert_eq!(signal_name(0), None);
        assert_eq!(signal_name(99), None);
    }

    #[test]
    fn cli_args_split_and_substitute_rom_placeholder() {
        assert_eq!(
            cli_args_for("--rom {rom} --fullscreen", "/roms/game.sfc"),
            vec!["--rom", "/roms/game.sfc", "--fullscreen"]
        );
        assert_eq!(
            cli_args_for("{rom}", "/roms/game.sfc"),
            vec!["/roms/game.sfc"]
        );
        // Only the first placeholder in a piece is replaced (JS String#replace).
        assert_eq!(cli_args_for("{rom}{rom}", "/r.sfc"), vec!["/r.sfc{rom}"]);
    }

    #[test]
    fn staged_rom_filename_prefers_configured_name() {
        let rom = RomRecord {
            sha1: "abc123".to_string(),
            md5: "def456".to_string(),
            source_path: "/tmp/game.sfc".to_string(),
            cached_path: "/data/roms/game.sfc".to_string(),
            extension: ".sfc".to_string(),
            size: 1024,
            validated_at: 0,
        };
        assert_eq!(staged_rom_filename(&rom, Some("custom.sfc")), "custom.sfc");
        assert_eq!(staged_rom_filename(&rom, None), "abc123.sfc");
    }

    #[test]
    fn stderr_tail_keeps_only_the_last_4096_bytes() {
        let mut tail = String::new();
        append_tail(&mut tail, &"a".repeat(5000));
        assert_eq!(tail.len(), STDERR_TAIL_LIMIT);
        assert!(tail.bytes().all(|byte| byte == b'a'));

        append_tail(&mut tail, "b");
        assert_eq!(tail.len(), STDERR_TAIL_LIMIT);
        assert!(tail.ends_with('b'));
    }

    #[test]
    fn stderr_tail_never_splits_a_utf8_character() {
        let mut tail = String::new();
        append_tail(&mut tail, &format!("{}é", "x".repeat(4095)));
        assert_eq!(tail.len(), STDERR_TAIL_LIMIT);
        assert!(tail.ends_with('é'));
    }

    #[test]
    fn parses_ppid_from_proc_stat() {
        // Normal line: pid (comm) state ppid ...
        assert_eq!(
            parse_stat_ppid("1234 (soh) S 42 1234 1234 0 -1 4194560"),
            Some(42)
        );
        // `comm` may contain spaces and parentheses; only the last `)` counts.
        assert_eq!(
            parse_stat_ppid("77 (game (x86-64)) R 1 77 77 0 -1"),
            Some(1)
        );
        assert_eq!(parse_stat_ppid("not a stat line"), None);
        assert_eq!(parse_stat_ppid("1 (init)"), None);
    }
}
