use std::path::PathBuf;

/// Errors returned by the runtime.
///
/// Messages are shown to users in the Android app, so they are plain
/// sentences and never contain secrets.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("network error: {0}")]
    Http(String),

    #[error("checksum mismatch for {artifact}: expected {expected}, got {actual}")]
    ChecksumMismatch {
        artifact: String,
        expected: String,
        actual: String,
    },

    #[error("size mismatch for {artifact}: expected {expected} bytes, got {actual} bytes")]
    SizeMismatch {
        artifact: String,
        expected: u64,
        actual: u64,
    },

    #[error("unsupported: {0}")]
    Unsupported(String),

    #[error("unsafe archive entry: {0}")]
    UnsafeArchive(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("already exists: {0}")]
    AlreadyExists(String),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("operation cancelled")]
    Canceled,

    #[error("process error: {0}")]
    Process(String),

    #[error("invalid JSON: {0}")]
    Json(#[from] serde_json::Error),

    #[error("backend is not available: {0}")]
    BackendUnavailable(String),

    #[error("not enough free storage at {path}: need {need_mb} MB, have {free_mb} MB")]
    NotEnoughSpace {
        path: PathBuf,
        need_mb: u64,
        free_mb: u64,
    },
}

pub type Result<T> = std::result::Result<T, Error>;
