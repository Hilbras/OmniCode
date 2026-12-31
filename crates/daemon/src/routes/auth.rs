//! Auth routes: `#token=` exchange, session info and logout.

use std::sync::Arc;

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::Response;
use axum::{Extension, Json};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, ClientIdentity, Grant, SESSION_COOKIE};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::state::DaemonState;

/// Body of `POST /api/v1/auth/exchange`.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExchangeBody {
    /// Per-start daemon token or `OMNICODE_PASSWORD`.
    pub token: String,
    /// Requested grant: `read` or `interactive` (default `interactive`).
    #[serde(default)]
    pub grant: Option<String>,
}

fn no_store(response: &mut Response) {
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
}

fn set_cookie(response: &mut Response, value: &str) {
    if let Ok(cookie) = HeaderValue::from_str(value) {
        response.headers_mut().insert(header::SET_COOKIE, cookie);
    }
}

/// `POST /api/v1/auth/exchange` (public): exchange a root secret for an
/// HttpOnly session cookie with a `read` or `interactive` grant.
pub async fn exchange(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    headers: HeaderMap,
    payload: Result<Json<ExchangeBody>, JsonRejection>,
) -> Response {
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let identity = match ClientIdentity::from_headers(&headers) {
        Ok(Some(identity)) => identity,
        Ok(None) => ClientIdentity::default(),
        Err(error) => return error.response(&req_id.0),
    };
    let grant = match body.grant.as_deref().map(str::trim) {
        None => Grant::Interactive,
        Some(raw) => match raw.to_ascii_lowercase().as_str() {
            "read" => Grant::Read,
            "interactive" => Grant::Interactive,
            other => {
                return ApiError::new(
                    ApiErrorCode::InvalidRequest,
                    format!("grant must be 'read' or 'interactive', got '{other}'"),
                )
                .with_details(json!({
                    "field": "grant",
                    "allowed": ["read", "interactive"]
                }))
                .response(&req_id.0);
            }
        },
    };
    if state.auth.verify_secret(&body.token).is_none() {
        return ApiError::new(ApiErrorCode::Unauthorized, "invalid token").response(&req_id.0);
    }
    let session = match state.auth.issue_session(grant, identity.clone()) {
        Ok(session) => session,
        Err(_) => {
            return ApiError::new(ApiErrorCode::Internal, "could not issue session")
                .response(&req_id.0);
        }
    };
    let mut response = envelope::ok(
        json!({ "grant": grant.as_str(), "identity": identity }),
        &req_id.0,
    );
    set_cookie(
        &mut response,
        &format!("{SESSION_COOKIE}={session}; Path=/; HttpOnly; SameSite=Strict; Max-Age=86400"),
    );
    no_store(&mut response);
    response
}

/// `GET /api/v1/auth/session` (read grant): current identity and grant.
pub async fn session(
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(error) = auth.require(Grant::Read) {
        return error.response(&req_id.0);
    }
    envelope::ok(
        json!({
            "identity": auth.identity,
            "grant": auth.grant.as_str(),
            "credential": auth.kind.as_str(),
            "session": auth.session_id.is_some(),
        }),
        &req_id.0,
    )
}

/// `POST /api/v1/auth/logout` (interactive grant): revoke the session cookie.
pub async fn logout(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(error) = auth.require(Grant::Interactive) {
        return error.response(&req_id.0);
    }
    let logged_out = auth
        .session_id
        .as_deref()
        .map(|id| state.auth.revoke_session(id))
        .unwrap_or(false);
    let mut response = envelope::ok(json!({ "logged_out": logged_out }), &req_id.0);
    set_cookie(
        &mut response,
        &format!("{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0"),
    );
    no_store(&mut response);
    response
}
