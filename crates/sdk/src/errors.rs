//! SDK error envelope: code, category, retryable, session/turn ids (minimax shape).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Coarse error category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCategory {
    Config,
    Runtime,
    Internal,
}

/// One typed error for every SDK surface (local or over a channel).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SdkError {
    pub code: String,
    pub category: ErrorCategory,
    pub message: String,
    #[serde(default)]
    pub retryable: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stderr_tail: Option<String>,
}

impl SdkError {
    pub fn new(code: &str, category: ErrorCategory, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            category,
            message: message.into(),
            retryable: false,
            session_id: None,
            turn_id: None,
            stderr_tail: None,
        }
    }

    pub fn config(message: impl Into<String>) -> Self {
        Self::new("config_error", ErrorCategory::Config, message)
    }

    pub fn runtime(message: impl Into<String>) -> Self {
        Self::new("runtime_error", ErrorCategory::Runtime, message)
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal_error", ErrorCategory::Internal, message)
    }

    pub fn retryable(mut self) -> Self {
        self.retryable = true;
        self
    }

    pub fn with_session(mut self, id: impl Into<String>) -> Self {
        self.session_id = Some(id.into());
        self
    }
}

impl std::fmt::Display for SdkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}", self.code, self.message)
    }
}

impl std::error::Error for SdkError {}

impl From<omnicode_kernel::KernelError> for SdkError {
    fn from(e: omnicode_kernel::KernelError) -> Self {
        let code = match &e {
            omnicode_kernel::KernelError::SessionNotFound(_) => "session_not_found",
            omnicode_kernel::KernelError::SessionExists(_) => "session_exists",
            omnicode_kernel::KernelError::InvalidState(_) => "invalid_state",
            omnicode_kernel::KernelError::InboxConflict { .. } => "inbox_conflict",
            omnicode_kernel::KernelError::CorruptWire { .. } => "corrupt_wire",
            omnicode_kernel::KernelError::Protocol(_) => "protocol_error",
            _ => "kernel_error",
        };
        SdkError::new(code, ErrorCategory::Runtime, e.to_string())
    }
}

/// Result alias.
pub type SdkResult<T> = std::result::Result<T, SdkError>;
