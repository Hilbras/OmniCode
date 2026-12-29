//! Typed errors for session archive export/import, transfer and conflict
//! reporting (spec 0023d).

use serde::{Deserialize, Serialize};

/// Reserved conflict kinds for `ImportConflictError`.
pub const CONFLICT_SESSION_ID: &str = "session_id";
pub const CONFLICT_ARCHIVE: &str = "archive";

/// Typed import conflict (session id collision, archive shape conflict).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("import conflict ({kind}): {message}")]
pub struct ImportConflictError {
    pub kind: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl ImportConflictError {
    pub fn session_id(id: &str) -> Self {
        Self {
            kind: CONFLICT_SESSION_ID.to_string(),
            message: format!("session '{id}' already exists (use force to replace it)"),
            path: None,
        }
    }

    pub fn archive(message: impl Into<String>, path: Option<String>) -> Self {
        Self {
            kind: CONFLICT_ARCHIVE.to_string(),
            message: message.into(),
            path,
        }
    }
}

/// Typed message conflict: two events claim the same target sequence slot with
/// different content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[error("message conflict for {message_id}: {message}")]
pub struct MessageConflictError {
    pub message_id: String,
    pub message: String,
}

/// Archive/transfer error type.
#[derive(Debug, thiserror::Error)]
pub enum SessionTransferError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("json: {0}")]
    Json(#[from] serde_json::Error),
    #[error("kernel: {0}")]
    Kernel(String),
    #[error("zip: {0}")]
    Zip(String),
    #[error("session not found: {0}")]
    SessionNotFound(String),
    #[error("invalid archive: {0}")]
    InvalidArchive(String),
    #[error("hash mismatch for {path}: expected {expected}, got {actual}")]
    HashMismatch {
        path: String,
        expected: String,
        actual: String,
    },
    #[error(transparent)]
    ImportConflict(#[from] ImportConflictError),
    #[error(transparent)]
    MessageConflict(#[from] MessageConflictError),
    #[error("password required for encrypted export")]
    PasswordRequired,
    #[error("wrong password or corrupted encrypted export")]
    WrongPassword,
    #[error("crypto: {0}")]
    Crypto(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
}

impl From<omnicode_kernel::KernelError> for SessionTransferError {
    fn from(error: omnicode_kernel::KernelError) -> Self {
        Self::Kernel(error.to_string())
    }
}

impl From<omnicode_protocol::ProtoError> for SessionTransferError {
    fn from(error: omnicode_protocol::ProtoError) -> Self {
        Self::InvalidArchive(error.to_string())
    }
}

impl From<zip::result::ZipError> for SessionTransferError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(error.to_string())
    }
}

/// Result alias for archive/transfer operations.
pub type TransferResult<T> = std::result::Result<T, SessionTransferError>;
