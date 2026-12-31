//! Session CRUD and lifecycle routes (`/api/v1/sessions`, `/api/v2/sessions`).

use std::path::Path;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::routes::{parse_query, require};
use crate::service::map_sdk_error;
use crate::state::DaemonState;

#[derive(Debug, Deserialize, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ListQuery {
    #[serde(default)]
    pub include_archived: Option<bool>,
    #[serde(default)]
    pub limit: Option<usize>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub work_dir: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PatchBody {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub profile: Option<String>,
    #[serde(default)]
    pub agent_file: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub permission_mode: Option<String>,
    #[serde(default)]
    pub plan_mode: Option<bool>,
}

#[derive(Debug, Deserialize, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ForkBody {
    #[serde(default)]
    pub at_seq: Option<u64>,
}

#[derive(Debug, Deserialize, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ExportQuery {
    #[serde(default)]
    pub include_history: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ImportBody {
    pub document: Value,
}

/// `GET /api/v1/sessions` and `/api/v2/sessions` (read).
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    query: Result<axum::extract::Query<ListQuery>, axum::extract::rejection::QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let mut sessions = match state
        .sessions
        .list_sessions(query.include_archived.unwrap_or(false))
    {
        Ok(sessions) => sessions,
        Err(error) => return error.response(&req_id.0),
    };
    if let Some(limit) = query.limit {
        if limit == 0 {
            return ApiError::new(ApiErrorCode::InvalidRequest, "limit must be at least 1")
                .response(&req_id.0);
        }
        sessions.truncate(limit);
    }
    envelope::ok(json!({ "sessions": sessions }), &req_id.0)
}

/// `POST /api/v1/sessions` (interactive).
pub async fn create(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    payload: Result<Json<CreateBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let title = body.title.unwrap_or_else(|| "New Session".to_string());
    let work_dir = body.work_dir.unwrap_or_default();
    let runtime = match state.sessions.create_session(&title, &work_dir) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match state.sessions.session_view(&runtime) {
        Ok(view) => envelope::ok_status(StatusCode::CREATED, json!({ "session": view }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/sessions/{id}` (read).
pub async fn get(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match state.sessions.session_view(&runtime) {
        Ok(view) => envelope::ok(json!({ "session": view }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

fn apply_patch(state: &DaemonState, id: &str, body: PatchBody) -> Result<Value, ApiError> {
    let runtime = state.sessions.runtime(id)?;
    let handle = &runtime.handle;
    if body.agent_file.is_some() && body.profile.is_none() {
        return Err(ApiError::new(
            ApiErrorCode::InvalidRequest,
            "profile is required when agent_file is set",
        ));
    }
    if let Some(title) = body.title {
        handle.rename(&title).map_err(map_sdk_error)?;
    }
    if let Some(profile) = body.profile {
        handle
            .bind_agent_profile(&profile, body.agent_file.as_deref().map(Path::new))
            .map_err(map_sdk_error)?;
    }
    if let Some(model) = body.model {
        if model.trim().is_empty() {
            return Err(ApiError::new(
                ApiErrorCode::InvalidRequest,
                "model must not be empty",
            ));
        }
        handle.set_model_override(Some(model));
    }
    if let Some(mode) = body.permission_mode {
        handle.set_permission(&mode).map_err(map_sdk_error)?;
    }
    if let Some(enabled) = body.plan_mode {
        handle.set_plan_mode(enabled).map_err(map_sdk_error)?;
    }
    state.sessions.session_view(&runtime)
}

/// `PATCH /api/v1/sessions/{id}` (interactive): title, profile/agent config,
/// model override, permission mode and plan mode.
pub async fn patch(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<PatchBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match apply_patch(&state, &id, body) {
        Ok(view) => envelope::ok(json!({ "session": view }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v1/sessions/{id}` (interactive).
pub async fn delete(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    match state.sessions.delete_session(&id) {
        Ok(()) => envelope::ok(json!({ "deleted": id }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

fn set_archived(state: &DaemonState, id: &str, archived: bool) -> Result<Value, ApiError> {
    let runtime = state.sessions.runtime(id)?;
    let (view, event) = state.sessions.set_archived(&runtime, archived)?;
    Ok(json!({ "session": view, "event": event }))
}

/// `POST /api/v1/sessions/{id}/archive` and `/api/v2/sessions/{id}/archive`.
pub async fn archive(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    match set_archived(&state, &id, true) {
        Ok(data) => envelope::ok(data, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/restore` and `/api/v2/sessions/{id}/restore`.
pub async fn restore(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    match set_archived(&state, &id, false) {
        Ok(data) => envelope::ok(data, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/fork` (interactive).
pub async fn fork(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<ForkBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let handle = match state.sessions.harness().fork_session(&id, body.at_seq) {
        Ok(handle) => handle,
        Err(error) => return map_sdk_error(error).response(&req_id.0),
    };
    let runtime = state.sessions.cache_handle(handle);
    match state.sessions.session_view(&runtime) {
        Ok(view) => envelope::ok(json!({ "session": view }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/undo` (interactive).
pub async fn undo(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match runtime.handle.undo() {
        Ok(seq) => envelope::ok(json!({ "seq": seq }), &req_id.0),
        Err(error) => map_sdk_error(error).response(&req_id.0),
    }
}

/// `GET /api/v1/sessions/{id}/export` (read).
pub async fn export(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<axum::extract::Query<ExportQuery>, axum::extract::rejection::QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    let document = if query.include_history {
        runtime.handle.export_with_history(true)
    } else {
        runtime.handle.export()
    };
    match document {
        Ok(document) => envelope::ok(json!({ "document": document }), &req_id.0),
        Err(error) => map_sdk_error(error).response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/import` (interactive).
pub async fn import_session(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    payload: Result<Json<ImportBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let meta = match state.sessions.harness().import_session(&body.document) {
        Ok(meta) => meta,
        Err(error) => return map_sdk_error(error).response(&req_id.0),
    };
    let runtime = match state.sessions.runtime(&meta.id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match state.sessions.session_view(&runtime) {
        Ok(view) => envelope::ok(json!({ "session": view }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}
