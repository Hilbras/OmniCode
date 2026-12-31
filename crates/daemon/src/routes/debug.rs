//! Debug routes (`/api/v1/debug/*`, spec 0025e R53): read-only store and
//! runtime facts for the inspector. Off unless `[daemon].debug = true` or
//! `OMNICODE_DAEMON_DEBUG=1`; admin-only even then.

use std::sync::Arc;

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path as AxumPath, Query, State};
use axum::response::Response;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::models::{DebugEventsQuery, DebugModelQuery};
use crate::routes::{parse_query, require};
use crate::service::debug;
use crate::state::DaemonState;

fn gate(
    state: &DaemonState,
    auth: &crate::auth::AuthContext,
    request_id: &str,
) -> Result<(), Response> {
    require(auth, request_id, Grant::Admin)?;
    debug::require_enabled(state).map_err(|error| error.response(request_id))
}

/// `GET /api/v1/debug/subsystems` (admin, debug only).
pub async fn subsystems(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = gate(&state, &auth, &req_id.0) {
        return response;
    }
    envelope::ok(debug::subsystems(&state), &req_id.0)
}

/// `GET /api/v1/debug/sessions/{id}/events?limit=` (admin, debug only).
pub async fn events(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<DebugEventsQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = gate(&state, &auth, &req_id.0) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let limit = query.limit.unwrap_or(50).clamp(1, 500);
    match debug::events(&state, &id, limit) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/debug/sessions/{id}/transcript?limit=` (admin, debug only).
pub async fn transcript(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<DebugEventsQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = gate(&state, &auth, &req_id.0) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let limit = query.limit.unwrap_or(50).clamp(1, 500);
    match debug::transcript(&state, &id, limit) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/debug/interactions` (admin, debug only).
pub async fn interactions(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = gate(&state, &auth, &req_id.0) {
        return response;
    }
    envelope::ok(debug::interactions(&state), &req_id.0)
}

/// `GET /api/v1/debug/models?provider=&model=` (admin, debug only).
pub async fn model(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    query: Result<Query<DebugModelQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = gate(&state, &auth, &req_id.0) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let config = match crate::service::settings::load_config(&state.home) {
        Ok(layered) => layered.effective,
        Err(error) => return error.response(&req_id.0),
    };
    match debug::model(&state, &config, &query.provider, &query.model) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/debug/paths` (admin, debug only).
pub async fn paths(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = gate(&state, &auth, &req_id.0) {
        return response;
    }
    envelope::ok(debug::paths(&state.home), &req_id.0)
}
