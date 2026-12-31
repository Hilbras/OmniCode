//! Workspace routes (spec 0025e R43): the effective additional roots of a
//! session and `/add-dir` mutations, reusing the SDK workspace helpers.

use std::sync::Arc;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path as AxumPath, Query, State};
use axum::response::Response;
use axum::{Extension, Json};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{WorkspaceBody, WorkspaceQuery, WorkspaceResponse};
use crate::routes::require;
use crate::service::workspaces;
use crate::state::DaemonState;

/// The session's work dir (home when unset) and its layered config.
fn session_scope(
    state: &DaemonState,
    id: &str,
) -> Result<(std::path::PathBuf, omnicode_config::Config), ApiError> {
    let runtime = state.sessions.runtime(id)?;
    let work_dir = crate::service::fs::workspace_dir(&runtime.handle.meta().work_dir, &state.home);
    if !work_dir.is_dir() {
        return Err(ApiError::new(
            ApiErrorCode::NotFound,
            format!("workspace directory does not exist: {}", work_dir.display()),
        ));
    }
    let config = crate::service::settings::load_config(&state.home)?.effective;
    Ok((work_dir, config))
}

fn respond(
    roots: &workspaces::WorkspaceRoots,
    work_dir: &std::path::Path,
    request_id: &str,
) -> Response {
    envelope::ok(
        serde_json::from_value::<WorkspaceResponse>(workspaces::roots_json(roots, work_dir))
            .unwrap_or_else(|_| WorkspaceResponse {
                work_dir: work_dir.display().to_string(),
                additional_dirs: roots.roots.clone(),
                local_dirs: roots.local.clone(),
            }),
        request_id,
    )
}

/// `GET /api/v1/sessions/{id}/workspaces` (read).
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let (work_dir, config) = match session_scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    let roots = workspaces::list(&config, &work_dir);
    respond(&roots, &work_dir, &req_id.0)
}

/// `POST /api/v1/sessions/{id}/workspaces` (interactive): `/add-dir <path>`.
pub async fn add(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<WorkspaceBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let (work_dir, config) = match session_scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    match workspaces::add(&config, &work_dir, &body.path) {
        Ok(roots) => respond(&roots, &work_dir, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v1/sessions/{id}/workspaces?path=` (interactive): remove one
/// project-local entry.
pub async fn remove(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<WorkspaceQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let query = match crate::routes::parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let (work_dir, config) = match session_scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    match workspaces::remove(&config, &work_dir, &query.path) {
        Ok(roots) => respond(&roots, &work_dir, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}
