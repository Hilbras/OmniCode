//! Provider and model routes (spec 0025d R36–R37): list, offline catalog,
//! live discovery/refresh, the runtime check, and add/update/remove.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::response::Response;
use axum::{Extension, Json};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{CheckBody, DeletedResponse, DiscoveredModels, ProviderBody, ProviderPatch};
use crate::routes::require;
use crate::service::providers::{self, catalog};
use crate::service::{providers_edit, settings};
use crate::state::DaemonState;

/// `GET /api/v1/providers` (read): presets plus configured entries.
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match settings::load_config(&state.home) {
        Ok(layered) => envelope::ok(providers::list(&layered, &state.home), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/models` (read): offline catalog of preset and configured models.
pub async fn models(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match settings::load_config(&state.home) {
        Ok(layered) => envelope::ok(catalog(&layered.effective), &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/models/refresh` (admin): discover models for every
/// configured provider and persist them (or report per provider on failure).
pub async fn refresh(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    match providers::refresh_all(&state.home).await {
        Ok(summary) => envelope::ok(summary, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/providers/{id}/models` (read): known models, no network.
pub async fn known_models(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let layered = match settings::load_config(&state.home) {
        Ok(layered) => layered,
        Err(error) => return error.response(&req_id.0),
    };
    match providers::models_for(&layered.effective, &id) {
        Some(models) => envelope::ok(
            DiscoveredModels {
                id,
                added: Vec::new(),
                models,
                saved: false,
            },
            &req_id.0,
        ),
        None => ApiError::new(ApiErrorCode::NotFound, format!("unknown provider '{id}'"))
            .response(&req_id.0),
    }
}

/// `POST /api/v1/providers/{id}/models` (admin): live `/models` discovery
/// for one provider; nothing is saved.
pub async fn discover(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let layered = match settings::load_config(&state.home) {
        Ok(layered) => layered,
        Err(error) => return error.response(&req_id.0),
    };
    match providers::discover(&layered.effective, &state.home, &id).await {
        Ok(models) => envelope::ok(
            DiscoveredModels {
                id,
                added: Vec::new(),
                models,
                saved: false,
            },
            &req_id.0,
        ),
        Err(message) => ApiError::new(ApiErrorCode::InvalidRequest, message).response(&req_id.0),
    }
}

/// `POST /api/v1/providers/{id}/check` (read): resolve the provider like a
/// turn would; `ok: false` carries the SDK's message, never a key.
pub async fn check(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<CheckBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match settings::load_config(&state.home) {
        Ok(layered) => envelope::ok(
            providers::check(&layered.effective, &state.home, &id, &body),
            &req_id.0,
        ),
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/providers` (admin): add a custom provider (or configure a
/// preset under an explicit id); `api_key` goes to the credential store.
pub async fn add(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    payload: Result<Json<ProviderBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match providers_edit::add(&state.home, &body) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `PATCH /api/v1/providers/{id}` (admin): update the given fields.
pub async fn update(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<ProviderPatch>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    match providers_edit::update(&state.home, &id, &body) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v1/providers/{id}` (admin): remove an entry and its credential.
pub async fn remove(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    match providers_edit::remove(&state.home, &id) {
        Ok(()) => envelope::ok(DeletedResponse { deleted: id }, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}
