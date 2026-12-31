//! Daemon authentication: per-start bearer token, optional
//! `OMNICODE_PASSWORD`, `#token=` bootstrap exchange into an in-memory session
//! with a grant (`read` / `interactive` / `admin`), and `ClientIdentity`.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::http::HeaderMap;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::error::{ApiError, ApiErrorCode, DaemonError};
pub use crate::identity::{ClientIdentity, ClientUiMode};

/// Token file name under the OmniCode home directory.
pub const TOKEN_FILE: &str = "daemon.token";
/// Session cookie name (HttpOnly, SameSite=Strict).
pub const SESSION_COOKIE: &str = "omnicode_session";
const TOKEN_BYTES: usize = 32;

/// Generate 32 random bytes as 64 lowercase hex characters.
pub fn generate_token() -> Result<String, String> {
    let mut bytes = [0u8; TOKEN_BYTES];
    getrandom::getrandom(&mut bytes).map_err(|error| format!("random source failed: {error}"))?;
    Ok(hex_encode(&bytes))
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

/// Write the per-start token to `path` with owner-only permissions (`0600`).
pub fn write_token_file(path: &Path, token: &str) -> Result<(), DaemonError> {
    if let Some(parent) = path.parent() {
        crate::state::ensure_private_dir(parent)?;
    }
    let tmp = path.with_extension("token.tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    {
        use std::io::Write as _;
        options.open(&tmp)?.write_all(token.as_bytes())?;
    }
    std::fs::rename(&tmp, path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Constant-time comparison for secrets (length difference is folded in; no
/// early exit on mismatched bytes).
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let a = a.as_bytes();
    let b = b.as_bytes();
    let max = a.len().max(b.len());
    let mut diff: u8 = if a.len() == b.len() { 0 } else { 1 };
    for index in 0..max {
        let left = a.get(index).copied().unwrap_or(0);
        let right = b.get(index).copied().unwrap_or(0);
        diff |= left ^ right;
    }
    diff == 0
}

/// Capability grant carried by a credential.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Grant {
    Read,
    Interactive,
    Admin,
}

impl Grant {
    pub const fn as_str(self) -> &'static str {
        match self {
            Grant::Read => "read",
            Grant::Interactive => "interactive",
            Grant::Admin => "admin",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "read" => Some(Grant::Read),
            "interactive" => Some(Grant::Interactive),
            "admin" => Some(Grant::Admin),
            _ => None,
        }
    }

    const fn rank(self) -> u8 {
        match self {
            Grant::Read => 0,
            Grant::Interactive => 1,
            Grant::Admin => 2,
        }
    }

    pub const fn at_least(self, required: Grant) -> bool {
        self.rank() >= required.rank()
    }
}

/// How the request authenticated.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CredentialKind {
    Token,
    Password,
    Session,
}

impl CredentialKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            CredentialKind::Token => "token",
            CredentialKind::Password => "password",
            CredentialKind::Session => "session",
        }
    }
}

/// Authenticated request context.
#[derive(Debug, Clone)]
pub struct AuthContext {
    pub grant: Grant,
    pub identity: ClientIdentity,
    pub kind: CredentialKind,
    pub session_id: Option<String>,
}

impl AuthContext {
    /// Require at least `required` grant; returns `403 forbidden_grant`.
    pub fn require(&self, required: Grant) -> Result<(), ApiError> {
        if self.grant.at_least(required) {
            Ok(())
        } else {
            Err(ApiError::new(
                ApiErrorCode::ForbiddenGrant,
                format!(
                    "this route requires the '{}' grant (current: '{}')",
                    required.as_str(),
                    self.grant.as_str()
                ),
            ))
        }
    }
}

#[derive(Clone)]
struct Session {
    grant: Grant,
    identity: ClientIdentity,
}

/// Bearer token / password / session store.
#[derive(Clone)]
pub struct Auth {
    token: String,
    password: Option<String>,
    sessions: Arc<Mutex<HashMap<String, Session>>>,
}

impl std::fmt::Debug for Auth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Auth")
            .field("token", &"<redacted>")
            .field("password", &self.password.as_ref().map(|_| "<redacted>"))
            .finish()
    }
}

impl Auth {
    pub fn new(token: impl Into<String>, password: Option<String>) -> Self {
        Self {
            token: token.into(),
            password,
            sessions: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Verify the per-start token or `OMNICODE_PASSWORD`; either grants Admin.
    pub fn verify_secret(&self, presented: &str) -> Option<Grant> {
        let token_ok = constant_time_eq(presented, &self.token);
        let password_ok = self
            .password
            .as_deref()
            .is_some_and(|password| constant_time_eq(presented, password));
        (token_ok || password_ok).then_some(Grant::Admin)
    }

    /// Authenticate a raw credential (root token/password or an issued session).
    pub fn authenticate(&self, credential: &str) -> Option<AuthContext> {
        let token_ok = constant_time_eq(credential, &self.token);
        let password_ok = self
            .password
            .as_deref()
            .is_some_and(|password| constant_time_eq(credential, password));
        if token_ok || password_ok {
            return Some(AuthContext {
                grant: Grant::Admin,
                identity: ClientIdentity::default(),
                kind: if token_ok {
                    CredentialKind::Token
                } else {
                    CredentialKind::Password
                },
                session_id: None,
            });
        }
        let sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        sessions.get(credential).map(|session| AuthContext {
            grant: session.grant,
            identity: session.identity.clone(),
            kind: CredentialKind::Session,
            session_id: Some(credential.to_string()),
        })
    }

    /// Issue an in-memory session for a browser bootstrap exchange.
    pub fn issue_session(
        &self,
        grant: Grant,
        identity: ClientIdentity,
    ) -> Result<String, DaemonError> {
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        for _ in 0..4 {
            let id = generate_token().map_err(DaemonError::Internal)?;
            if !sessions.contains_key(&id) {
                sessions.insert(id.clone(), Session { grant, identity });
                return Ok(id);
            }
        }
        Err(DaemonError::Internal(
            "could not allocate a unique session id".to_string(),
        ))
    }

    pub fn revoke_session(&self, session_id: &str) -> bool {
        self.sessions
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(session_id)
            .is_some()
    }
}

pub(crate) fn bearer_token(headers: &HeaderMap) -> Option<String> {
    let raw = headers
        .get(axum::http::header::AUTHORIZATION)?
        .to_str()
        .ok()?;
    let (scheme, value) = raw.trim().split_once(' ')?;
    if !scheme.eq_ignore_ascii_case("bearer") {
        return None;
    }
    let token = value.trim();
    (!token.is_empty()).then(|| token.to_string())
}

pub(crate) fn session_cookie(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(axum::http::header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let Some((name, value)) = part.trim().split_once('=') else {
            continue;
        };
        if name.trim() == SESSION_COOKIE {
            let value = value.trim();
            if !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// Credential presented by a request (bearer header first, then session cookie).
pub(crate) fn presented_credential(headers: &HeaderMap) -> Option<String> {
    bearer_token(headers).or_else(|| session_cookie(headers))
}

/// Authenticate a request from bearer/session cookie + client identity headers.
pub fn authenticate_headers(
    state: &crate::state::DaemonState,
    headers: &HeaderMap,
) -> Result<AuthContext, ApiError> {
    let Some(credential) = presented_credential(headers) else {
        return Err(ApiError::new(
            ApiErrorCode::Unauthorized,
            "missing bearer token",
        ));
    };
    let Some(mut context) = state.auth.authenticate(&credential) else {
        return Err(ApiError::new(
            ApiErrorCode::Unauthorized,
            "invalid credentials",
        ));
    };
    if let Some(identity) = ClientIdentity::from_headers(headers)? {
        context.identity = identity;
    }
    Ok(context)
}

/// Extractor wrapper for authenticated handlers.
#[derive(Debug, Clone)]
pub struct AuthExtract(pub AuthContext);

impl axum::extract::FromRequestParts<std::sync::Arc<crate::state::DaemonState>> for AuthExtract {
    type Rejection = axum::response::Response;

    async fn from_request_parts(
        parts: &mut axum::http::request::Parts,
        state: &std::sync::Arc<crate::state::DaemonState>,
    ) -> Result<Self, Self::Rejection> {
        let request_id = parts
            .extensions
            .get::<crate::admission::RequestId>()
            .map(|id| id.0.clone())
            .unwrap_or_default();
        authenticate_headers(state, &parts.headers)
            .map(AuthExtract)
            .map_err(|error| error.response(&request_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn constant_time_eq_handles_equal_and_length_mismatch() {
        assert!(constant_time_eq("same", "same"));
        assert!(!constant_time_eq("same", "diff"));
        assert!(!constant_time_eq("short", "longer"));
        assert!(!constant_time_eq("", "x"));
        assert!(constant_time_eq("", ""));
    }

    #[test]
    fn tokens_are_64_hex_chars_and_unique() {
        let first = generate_token().unwrap();
        let second = generate_token().unwrap();
        assert_eq!(first.len(), 64);
        assert!(first.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(first, second);
    }

    #[test]
    fn grant_levels_and_parse() {
        assert!(Grant::Admin.at_least(Grant::Interactive));
        assert!(Grant::Interactive.at_least(Grant::Read));
        assert!(!Grant::Read.at_least(Grant::Interactive));
        assert_eq!(Grant::parse("READ"), Some(Grant::Read));
        assert_eq!(Grant::parse("bogus"), None);
    }
}
