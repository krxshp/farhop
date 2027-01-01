//! Storage error types.

/// Failures from opening, migrating, querying, or importing Farhop storage.
#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    /// Underlying SQLite failure.
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    /// JSON encode or decode failure.
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
    /// Filesystem failure while opening a database path.
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    /// The storage mutex was poisoned by a previous panic.
    #[error("storage lock poisoned")]
    Poisoned,
    /// Nickname failed normalization or length checks.
    #[error("invalid nickname: {0}")]
    InvalidNickname(String),
    /// Another device already uses this normalized nickname.
    #[error("duplicate nickname: {0}")]
    DuplicateNickname(String),
    /// Tag failed normalization or length checks.
    #[error("invalid tag: {0}")]
    InvalidTag(String),
    /// A stored row could not be decoded into the domain model.
    #[error("corrupt stored record: {0}")]
    CorruptRecord(String),
    /// Device payload failed storage validation.
    #[error("invalid device: {0}")]
    InvalidDevice(String),
    /// Backup JSON is not valid or is missing required fields.
    #[error("corrupt backup: {0}")]
    CorruptBackup(String),
    /// Backup schema version is not supported by this build.
    #[error("unsupported backup version: {0}")]
    UnsupportedBackupVersion(u64),
    /// Database schema version is newer than this build understands.
    #[error("unsupported schema version: {0}")]
    UnsupportedSchemaVersion(i32),
    /// Database schema is older than this build and must be migrated by Farhop.
    #[error("outdated schema version: {found}, expected {expected}")]
    OutdatedSchema { found: i32, expected: i32 },
    /// A discovery record did not match the source being replaced.
    #[error("discovery source mismatch: expected {expected}, found {found}")]
    DiscoverySourceMismatch { expected: String, found: String },
    /// Duplicate discovery keys were supplied for one source.
    #[error("duplicate discovery key: {0}")]
    DuplicateDiscoveryKey(String),
}
