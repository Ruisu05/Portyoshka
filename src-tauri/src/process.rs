//! Helpers for spawning short-lived external helper processes.
//!
//! Portyoshka has no console of its own, so on Windows every console program it
//! spawns (`reg`, `tasklist`, `taskkill`, ...) would otherwise open a console
//! window that flashes for a moment. That is very visible - especially while a
//! port is running because the library (and therefore the Steam registry query)
//! is refreshed every few seconds. All helper processes go through
//! [`hidden_command`], which sets `CREATE_NO_WINDOW`; normal program launches
//! (the game itself, the self-updater) are unaffected.

use std::process::Command;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Builds a [`Command`] for a background helper process without a console
/// window on Windows.
#[cfg(windows)]
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    use std::os::windows::process::CommandExt;

    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// Builds a [`Command`] for a background helper process.
#[cfg(not(windows))]
pub fn hidden_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    Command::new(program)
}
