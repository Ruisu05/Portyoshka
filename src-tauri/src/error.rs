use serde::{Deserialize, Serialize};
use std::fmt;

/// Machine-readable error codes shared with the renderer. The names match the
/// `ErrorCode` union in `src/shared/types.ts` one-for-one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    NetworkOffline,
    RateLimited,
    ApiError,
    NoRelease,
    NoAsset,
    DownloadFailed,
    DownloadIncomplete,
    ChecksumMismatch,
    ExtractFailed,
    ExtractUnsupported,
    ExecutableMissing,
    RomExtensionUnsupported,
    RomHashMismatch,
    RomReadFailed,
    RomNotAttached,
    RomCopyFailed,
    LaunchFailed,
    AlreadyRunning,
    InstallBusy,
    Cancelled,
    DiskFull,
    SteamNotFound,
    SteamRunning,
    AlreadyExists,
    Unknown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppErrorInfo {
    pub code: ErrorCode,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

/// Internal error type used by services. Commands convert it into
/// [`AppErrorInfo`], which is what the renderer's `IpcResult` wrapper expects.
#[derive(Debug, Clone)]
pub struct AppError {
    info: AppErrorInfo,
}

impl AppError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            info: AppErrorInfo {
                code,
                message: message.into(),
                detail: None,
            },
        }
    }

    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        self.info.detail = Some(detail.into());
        self
    }

    pub fn unknown(message: impl Into<String>) -> Self {
        Self::new(ErrorCode::Unknown, message)
    }

    pub fn cancelled() -> Self {
        Self::new(ErrorCode::Cancelled, "Cancelled")
    }

    pub fn info(&self) -> AppErrorInfo {
        self.info.clone()
    }

    pub fn code(&self) -> ErrorCode {
        self.info.code
    }

    /// Maps a filesystem error, promoting out-of-space failures to DISK_FULL.
    pub fn io(context: impl Into<String>, err: std::io::Error) -> Self {
        let context = context.into();
        // ENOSPC (Linux/macOS), ERROR_DISK_FULL (112) and
        // ERROR_HANDLE_DISK_FULL (39) on Windows; libuv reports both Windows
        // codes as ENOSPC, so the Electron build mapped them to DISK_FULL too.
        if matches!(err.raw_os_error(), Some(28) | Some(39) | Some(112)) {
            return Self::new(
                ErrorCode::DiskFull,
                "Not enough disk space to finish the operation.",
            )
            .with_detail(err.to_string());
        }
        Self::new(ErrorCode::Unknown, context).with_detail(err.to_string())
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.info.message)?;
        if let Some(detail) = &self.info.detail {
            write!(f, ": {detail}")?;
        }
        Ok(())
    }
}

impl std::error::Error for AppError {}

impl From<AppError> for AppErrorInfo {
    fn from(err: AppError) -> Self {
        err.info
    }
}

impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::io("File operation failed", err)
    }
}

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        AppError::new(ErrorCode::Unknown, "Database error").with_detail(err.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
