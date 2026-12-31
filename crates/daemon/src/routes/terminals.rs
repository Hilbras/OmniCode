//! Terminal routes (spec 0054b): create, list, snapshot, rows, replay,
//! input, resize, title, single-use attach tickets, attach/promote/detach and
//! close over the persistent PTY service.

use std::sync::Arc;

use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path as AxumPath, Query, State};
use axum::response::Response;
use axum::{Extension, Json};
use omnicode_pty::{Role, TerminalSpec};
use serde_json::json;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{
    TerminalAttachBody, TerminalAttachResponse, TerminalCreateBody, TerminalDeletedResponse,
    TerminalInputBody, TerminalInputResponse, TerminalPromoteBody, TerminalPromoteResponse,
    TerminalReplayQuery, TerminalResizeBody, TerminalResizeResponse, TerminalRowsQuery,
    TerminalTicketBody, TerminalTicketResponse, TerminalTitleBody, TerminalTitleResponse,
    TerminalsResponse,
};
use crate::routes::{parse_query, require};
use crate::service::terminals::TerminalService;
use crate::state::DaemonState;

fn snapshot_json(snapshot: &omnicode_pty::TerminalSnapshot) -> serde_json::Value {
    serde_json::to_value(snapshot).unwrap_or(serde_json::Value::Null)
}

fn parse_role(raw: Option<&str>) -> Result<Role, ApiError> {
    match raw.map(str::trim).filter(|r| !r.is_empty()) {
        None | Some("controller") => Ok(Role::Controller),
        Some("observer") => Ok(Role::Observer),
        Some(other) => Err(ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("role must be controller or observer (got '{other}')"),
        )),
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Controller => "controller",
        Role::Observer => "observer",
    }
}

fn terminals(state: &DaemonState) -> &TerminalService {
    &state.terminals
}

/// `POST /api/v1/terminals` (interactive): start a terminal.
pub async fn create(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    payload: Result<Json<TerminalCreateBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let command = body
        .command
        .as_deref()
        .map(str::trim)
        .filter(|command| !command.is_empty())
        .unwrap_or("/bin/sh")
        .to_string();
    let mut spec = TerminalSpec::new(command).args(body.args);
    if let Some(cwd) = body.cwd.as_deref().filter(|cwd| !cwd.trim().is_empty()) {
        spec = spec.cwd(cwd);
    }
    for (key, value) in body.env {
        spec = spec.env(key, value);
    }
    let (rows, cols) = (
        body.rows.unwrap_or(spec.rows),
        body.cols.unwrap_or(spec.cols),
    );
    spec = spec.size(rows, cols);
    match terminals(&state).spawn(spec) {
        Ok(snapshot) => envelope::ok(snapshot, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/terminals` (read): every live terminal.
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let terminals = terminals(&state).list().iter().map(snapshot_json).collect();
    envelope::ok(TerminalsResponse { terminals }, &req_id.0)
}

/// `GET /api/v1/terminals/{id}` (read): the owned snapshot.
pub async fn get(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match terminals(&state).snapshot(&id) {
        Ok(snapshot) => envelope::ok(snapshot, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/terminals/{id}/rows?start=&count=` (read): bounded row read.
pub async fn rows(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<TerminalRowsQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    match terminals(&state).rows(&id, query.start.unwrap_or(0), query.count) {
        Ok(rows) => envelope::ok(rows, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/terminals/{id}/replay?offset=` (read): the raw replay tail
/// from an absolute byte offset (reconnect).
pub async fn replay(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<TerminalReplayQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    match terminals(&state).replay(&id, query.offset.unwrap_or(0)) {
        Ok(read) => envelope::ok(read, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/terminals/{id}/input` (interactive): write to the child.
pub async fn input(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<TerminalInputBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let data = match (body.text, body.data_base64) {
        (Some(text), None) => text.into_bytes(),
        (None, Some(encoded)) => match crate::service::uploads::decode_base64(&encoded) {
            Ok(bytes) => bytes,
            Err(error) => return error.response(&req_id.0),
        },
        (None, None) => {
            return ApiError::new(ApiErrorCode::InvalidRequest, "send 'text' or 'data_base64'")
                .response(&req_id.0);
        }
        (Some(_), Some(_)) => {
            return ApiError::new(
                ApiErrorCode::InvalidRequest,
                "send either 'text' or 'data_base64', not both",
            )
            .response(&req_id.0);
        }
    };
    if data.is_empty() {
        return ApiError::new(ApiErrorCode::InvalidRequest, "input is empty").response(&req_id.0);
    }
    match terminals(&state).write(&id, &data) {
        Ok(written) => envelope::ok(TerminalInputResponse { written }, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/terminals/{id}/resize` (interactive): ordered resize; the
/// reply carries the post-resize VT checkpoint.
pub async fn resize(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<TerminalResizeBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match terminals(&state).resize(&id, body.rows, body.cols) {
        Ok(checkpoint) => envelope::ok(
            TerminalResizeResponse {
                rows: body.rows,
                cols: body.cols,
                checkpoint,
            },
            &req_id.0,
        ),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/terminals/{id}/title` (interactive): user rename (null
/// clears it, the OSC title shows again).
pub async fn title(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<TerminalTitleBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match terminals(&state).set_title(&id, body.title) {
        Ok(title) => envelope::ok(TerminalTitleResponse { title }, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/terminals/{id}/tickets` (interactive): single-use 30 s
/// attach ticket.
pub async fn ticket(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<TerminalTicketBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let role = match parse_role(body.role.as_deref()) {
        Ok(role) => role,
        Err(error) => return error.response(&req_id.0),
    };
    match terminals(&state).issue_ticket(&id, role) {
        Ok((ticket, expires_in_ms)) => envelope::ok(
            TerminalTicketResponse {
                ticket,
                expires_in_ms,
            },
            &req_id.0,
        ),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/terminals/{id}/attach` (read): consume an attach ticket;
/// returns the granted role and a snapshot (follow with `/replay` from an
/// offset to catch up).
pub async fn attach(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<TerminalAttachBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let client = body
        .client
        .filter(|client| !client.trim().is_empty())
        .unwrap_or_else(|| auth.identity.client_id.clone());
    match terminals(&state).attach(&id, &client, &body.ticket) {
        Ok((role, snapshot)) => envelope::ok(
            TerminalAttachResponse {
                role: role_name(role).to_string(),
                snapshot: snapshot_json(&snapshot),
            },
            &req_id.0,
        ),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/terminals/{id}/promote` (interactive): make an attached
/// client the controller; the previous controller stays as observer.
pub async fn promote(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<TerminalPromoteBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match terminals(&state).promote(&id, &body.client) {
        Ok(role) => {
            let roles = terminals(&state).roles(&id);
            envelope::ok(
                TerminalPromoteResponse {
                    client: body.client,
                    role: role_name(role).to_string(),
                    controller: roles.controller().map(str::to_string),
                    observers: roles.observers().to_vec(),
                },
                &req_id.0,
            )
        }
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/terminals/{id}/detach` (read): remove a client from the
/// role table.
pub async fn detach(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<TerminalPromoteBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match terminals(&state).detach(&id, &body.client) {
        Ok(detached) => envelope::ok(json!({ "detached": detached }), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v1/terminals/{id}` (interactive): close (idempotent).
pub async fn close(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    match terminals(&state).close(&id) {
        Ok(()) => envelope::ok(TerminalDeletedResponse { deleted: id }, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}
