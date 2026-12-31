//! API error codes, the structured error envelope and daemon lifecycle errors.

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde_json::{Map, Value, json};

/// Stable HTTP API error codes (pinned table; see `specs/0025-daemon.md`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ApiErrorCode {
    Unauthorized,
    ForbiddenGrant,
    HostNotAllowed,
    OriginNotAllowed,
    RateLimited,
    BodyTooLarge,
    InvalidRequest,
    InvalidJson,
    NotFound,
    MethodNotAllowed,
    Conflict,
    SessionBusy,
    ManagedPolicy,
    ForbiddenPath,
    DebugDisabled,
    Internal,
}

impl ApiErrorCode {
    /// Every code in the pinned table (tests assert the table is complete).
    pub const ALL: &'static [ApiErrorCode] = &[
        ApiErrorCode::Unauthorized,
        ApiErrorCode::ForbiddenGrant,
        ApiErrorCode::HostNotAllowed,
        ApiErrorCode::OriginNotAllowed,
        ApiErrorCode::RateLimited,
        ApiErrorCode::BodyTooLarge,
        ApiErrorCode::InvalidRequest,
        ApiErrorCode::InvalidJson,
        ApiErrorCode::NotFound,
        ApiErrorCode::MethodNotAllowed,
        ApiErrorCode::Conflict,
        ApiErrorCode::SessionBusy,
        ApiErrorCode::ManagedPolicy,
        ApiErrorCode::ForbiddenPath,
        ApiErrorCode::DebugDisabled,
        ApiErrorCode::Internal,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            ApiErrorCode::Unauthorized => "unauthorized",
            ApiErrorCode::ForbiddenGrant => "forbidden_grant",
            ApiErrorCode::HostNotAllowed => "host_not_allowed",
            ApiErrorCode::OriginNotAllowed => "origin_not_allowed",
            ApiErrorCode::RateLimited => "rate_limited",
            ApiErrorCode::BodyTooLarge => "body_too_large",
            ApiErrorCode::InvalidRequest => "invalid_request",
            ApiErrorCode::InvalidJson => "invalid_json",
            ApiErrorCode::NotFound => "not_found",
            ApiErrorCode::MethodNotAllowed => "method_not_allowed",
            ApiErrorCode::Conflict => "conflict",
            ApiErrorCode::SessionBusy => "session_busy",
            ApiErrorCode::ManagedPolicy => "managed_policy",
            ApiErrorCode::ForbiddenPath => "forbidden_path",
            ApiErrorCode::DebugDisabled => "debug_disabled",
            ApiErrorCode::Internal => "internal",
        }
    }

    pub fn status(self) -> StatusCode {
        match self {
            ApiErrorCode::Unauthorized => StatusCode::UNAUTHORIZED,
            ApiErrorCode::ForbiddenGrant
            | ApiErrorCode::HostNotAllowed
            | ApiErrorCode::OriginNotAllowed => StatusCode::FORBIDDEN,
            ApiErrorCode::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            ApiErrorCode::BodyTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            ApiErrorCode::InvalidRequest | ApiErrorCode::InvalidJson => StatusCode::BAD_REQUEST,
            ApiErrorCode::NotFound => StatusCode::NOT_FOUND,
            ApiErrorCode::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            ApiErrorCode::Conflict | ApiErrorCode::SessionBusy => StatusCode::CONFLICT,
            ApiErrorCode::ManagedPolicy
            | ApiErrorCode::ForbiddenPath
            | ApiErrorCode::DebugDisabled => StatusCode::FORBIDDEN,
            ApiErrorCode::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

/// One structured API error (`{"error":{"code","message","details?"}}`).
#[derive(Debug, Clone)]
pub struct ApiError {
    pub code: ApiErrorCode,
    pub message: String,
    pub details: Option<Value>,
    pub retry_after_secs: Option<u64>,
}

impl ApiError {
    pub fn new(code: ApiErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            details: None,
            retry_after_secs: None,
        }
    }

    pub fn with_details(mut self, details: Value) -> Self {
        self.details = Some(details);
        self
    }

    pub fn with_retry_after(mut self, secs: u64) -> Self {
        self.retry_after_secs = Some(secs);
        self
    }

    /// Render the error envelope with the request id.
    pub fn response(&self, request_id: &str) -> Response {
        let mut error = Map::new();
        error.insert("code".to_string(), json!(self.code.as_str()));
        error.insert("message".to_string(), json!(self.message));
        if let Some(details) = &self.details {
            error.insert("details".to_string(), details.clone());
        }
        let body = json!({
            "ok": false,
            "error": Value::Object(error),
            "request_id": request_id,
        });
        let mut response = axum::Json(body).into_response();
        *response.status_mut() = self.code.status();
        if let Some(secs) = self.retry_after_secs
            && let Ok(value) = HeaderValue::from_str(&secs.to_string())
        {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        response
    }
}

/// Daemon lifecycle errors (startup/lock/bind/join).
#[derive(Debug, thiserror::Error)]
pub enum DaemonError {
    #[error("io: {0}")]
    Io(#[from] std::io::Error),
    #[error("daemon already running at {address} (pid {pid})")]
    AlreadyRunning { address: String, pid: u32 },
    #[error("invalid daemon configuration: {0}")]
    Config(String),
    #[error("internal: {0}")]
    Internal(String),
    #[error("server task failed: {0}")]
    Join(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn error_code_table_is_pinned() {
        let expected = [
            (ApiErrorCode::Unauthorized, "unauthorized", 401),
            (ApiErrorCode::ForbiddenGrant, "forbidden_grant", 403),
            (ApiErrorCode::HostNotAllowed, "host_not_allowed", 403),
            (ApiErrorCode::OriginNotAllowed, "origin_not_allowed", 403),
            (ApiErrorCode::RateLimited, "rate_limited", 429),
            (ApiErrorCode::BodyTooLarge, "body_too_large", 413),
            (ApiErrorCode::InvalidRequest, "invalid_request", 400),
            (ApiErrorCode::InvalidJson, "invalid_json", 400),
            (ApiErrorCode::NotFound, "not_found", 404),
            (ApiErrorCode::MethodNotAllowed, "method_not_allowed", 405),
            (ApiErrorCode::Conflict, "conflict", 409),
            (ApiErrorCode::SessionBusy, "session_busy", 409),
            (ApiErrorCode::ManagedPolicy, "managed_policy", 403),
            (ApiErrorCode::ForbiddenPath, "forbidden_path", 403),
            (ApiErrorCode::DebugDisabled, "debug_disabled", 403),
            (ApiErrorCode::Internal, "internal", 500),
        ];
        assert_eq!(ApiErrorCode::ALL.len(), expected.len());
        for (code, name, status) in expected {
            assert!(ApiErrorCode::ALL.contains(&code));
            assert_eq!(code.as_str(), name);
            assert_eq!(code.status().as_u16(), status);
        }
        let mut names: Vec<&str> = ApiErrorCode::ALL.iter().map(|code| code.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), ApiErrorCode::ALL.len());
    }
}
