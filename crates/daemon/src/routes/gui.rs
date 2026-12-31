//! GUI client-state routes (spec 0025e R51): a small persisted JSON object per
//! home so layout/selection state survives reloads.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::response::Response;
use axum::{Extension, Json};
use serde_json::Value;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{GuiStateBody, GuiStateResponse, GuiValueBody, GuiValueResponse};
use crate::routes::require;
use crate::service::gui_store;
use crate::state::DaemonState;

/// `GET /api/v1/gui/state` (read): the whole stored object.
pub async fn get_state(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let values = gui_store::read(&state.home);
    envelope::ok(
        GuiStateResponse {
            values: Value::Object(values),
        },
        &req_id.0,
    )
}

/// `PUT /api/v1/gui/state` (interactive): replace the whole object.
pub async fn put_state(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    payload: Result<Json<GuiStateBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match gui_store::replace(&state.home, &body.values) {
        Ok(values) => envelope::ok(
            GuiStateResponse {
                values: Value::Object(values),
            },
            &req_id.0,
        ),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/gui/state/{key}` (read): one key (`404` when unset).
pub async fn get_key(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(key): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match gui_store::get(&state.home, &key) {
        Some(value) => envelope::ok(GuiValueResponse { key, value }, &req_id.0),
        None => ApiError::new(
            ApiErrorCode::NotFound,
            format!("GUI state key '{key}' is unset"),
        )
        .response(&req_id.0),
    }
}

/// `PUT /api/v1/gui/state/{key}` (interactive): set one key (`null` clears).
pub async fn put_key(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(key): AxumPath<String>,
    payload: Result<Json<GuiValueBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match gui_store::put(&state.home, &key, body.value) {
        Ok(Some(value)) => envelope::ok(GuiValueResponse { key, value }, &req_id.0),
        Ok(None) => envelope::ok(
            GuiValueResponse {
                key,
                value: Value::Null,
            },
            &req_id.0,
        ),
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v1/gui/state/{key}` (interactive).
pub async fn delete_key(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(key): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    match gui_store::delete(&state.home, &key) {
        Ok(true) => envelope::ok(serde_json::json!({ "deleted": key }), &req_id.0),
        Ok(false) => ApiError::new(
            ApiErrorCode::NotFound,
            format!("GUI state key '{key}' is unset"),
        )
        .response(&req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}
