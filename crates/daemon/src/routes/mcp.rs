//! MCP server routes (`/api/v2/mcp`, spec 0025d R40): CRUD over
//! `<home>/mcp.json`, a connectivity test and the OAuth login flow.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::response::Response;
use axum::{Extension, Json};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::models::{McpAuthStart, McpDeletedResponse, McpPatchBody, McpServerBody, McpTestResult};
use crate::routes::require;
use crate::service::{mcp, mcp_auth};
use crate::state::DaemonState;

/// `GET /api/v2/mcp` (read): configured servers with token status.
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match mcp::list(&state.home) {
        Ok(servers) => envelope::ok(servers, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v2/mcp` (admin): add a server entry.
pub async fn add(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    payload: Result<Json<McpServerBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match mcp::add(&state.home, &body) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `PATCH /api/v2/mcp/{name}` (admin): replace the entry and/or enable flag.
pub async fn update(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(name): AxumPath<String>,
    payload: Result<Json<McpPatchBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match mcp::update(&state.home, &name, &body) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v2/mcp/{name}` (admin): remove a server entry.
pub async fn remove(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(name): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    match mcp::remove(&state.home, &name) {
        Ok(deleted) => envelope::ok(McpDeletedResponse { deleted }, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v2/mcp/{name}/test` (admin): connect, list tools, ping. The
/// body is always `200`; `ok` and `error` carry the result.
pub async fn test(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(name): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let result: McpTestResult = mcp_auth::test(&state.home, &state.home, &name).await;
    envelope::ok(result, &req_id.0)
}

/// `GET /api/v2/mcp/{name}/auth` (read): OAuth token status.
pub async fn auth_status(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(name): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match mcp_auth::auth_status(&state.home, &name) {
        Ok(status) => envelope::ok(status, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v2/mcp/{name}/auth` (admin): start an OAuth login; the daemon
/// waits for the callback in the background and stores the tokens.
pub async fn auth_start(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(name): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    match mcp_auth::start_auth(&state.home, &name).await {
        Ok(start) => envelope::ok(
            McpAuthStart {
                authorization_url: start.authorization_url,
                expires_in_ms: start.expires_in_ms,
            },
            &req_id.0,
        ),
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v2/mcp/{name}/auth` (admin): revoke the stored tokens.
pub async fn auth_revoke(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(name): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    match mcp_auth::revoke_auth(&state.home, &name).await {
        Ok(status) => envelope::ok(status, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}
