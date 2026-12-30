//! Typed auth errors (spec 0029).

/// Failure class for auth, token storage and managed-account operations.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AuthError {
    #[error("oauth request failed: {0}")]
    Connection(String),
    #[error("oauth server error: {0}")]
    OAuth(String),
    #[error("oauth unauthorized: {0}")]
    Unauthorized(String),
    #[error("authorization denied: {0}")]
    AccessDenied(String),
    #[error("device code expired")]
    DeviceCodeExpired,
    #[error("device authorization timed out")]
    DeviceCodeTimeout,
    #[error("login cancelled")]
    Cancelled,
    #[error("no stored token for {0}")]
    MissingToken(String),
    #[error("invalid token name: {0}")]
    InvalidTokenName(String),
    #[error("token storage error: {0}")]
    Storage(String),
    #[error("config error: {0}")]
    Config(String),
    #[error("managed endpoint rejected credentials: {0}")]
    ManagedUnauthorized(String),
    #[error("managed request failed: {0}")]
    Managed(String),
    #[error("invalid response: {0}")]
    InvalidResponse(String),
}
