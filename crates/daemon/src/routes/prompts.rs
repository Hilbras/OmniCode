//! Prompt, steer, cancel, queue and writer-lease routes for a session.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::{Extension, Json};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::routes::require;
use crate::service::PromptResult;
use crate::state::DaemonState;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PromptBody {
    pub text: String,
    #[serde(default)]
    pub wait: Option<bool>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct TextBody {
    pub text: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct QueueBody {
    pub text: String,
    #[serde(default)]
    pub item_id: Option<String>,
}

/// `POST /api/v1/sessions/{id}/prompt` (interactive): 200 synced turn when
/// `wait: true`, otherwise 202 accepted with events delivered over WS.
pub async fn prompt(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<PromptBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    let wait = body.wait.unwrap_or(false);
    match state
        .sessions
        .start_prompt(runtime, &auth, body.text, wait)
        .await
    {
        Ok(PromptResult::Accepted) => envelope::ok_status(
            StatusCode::ACCEPTED,
            json!({ "accepted": true, "session_id": id }),
            &req_id.0,
        ),
        Ok(PromptResult::Turn(turn)) => envelope::ok(json!({ "turn": turn }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/steer` (interactive).
pub async fn steer(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<TextBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match state.sessions.steer(&runtime, &body.text) {
        Ok(event) => envelope::ok(json!({ "event": event }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/cancel` (interactive).
pub async fn cancel(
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
    match state.sessions.cancel(&runtime) {
        Ok(event) => envelope::ok(json!({ "event": event }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/queue` (interactive): durable inbox admission.
pub async fn queue(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<QueueBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match state.sessions.queue(&runtime, &body.text, body.item_id) {
        Ok(data) => envelope::ok(json!({ "session_id": id, "admission": data }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/lease` (interactive): acquire exclusive writer lease.
pub async fn acquire_lease(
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
    match state.sessions.acquire_lease(&runtime, &auth) {
        Ok(lease) => envelope::ok(json!({ "session_id": id, "lease": lease }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v1/sessions/{id}/lease` (interactive): release the writer lease.
pub async fn release_lease(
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
    match state.sessions.release_lease(&runtime, &auth) {
        Ok(released) => envelope::ok(json!({ "session_id": id, "released": released }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}
