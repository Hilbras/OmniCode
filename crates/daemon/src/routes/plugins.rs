//! Plugin routes (spec 0025e R50): installed plugins with diagnostics, local
//! install, enable/disable and removal.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::response::Response;
use axum::{Extension, Json};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::models::{PluginEnableBody, PluginInstallBody, PluginsResponse};
use crate::routes::require;
use crate::routes::typed;
use crate::service::{plugins, settings};
use crate::state::DaemonState;

fn config(state: &DaemonState) -> Result<omnicode_config::Config, crate::error::ApiError> {
    Ok(settings::load_config(&state.home)?.effective)
}

/// `GET /api/v1/plugins` (read).
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match config(&state) {
        Ok(config) => {
            match typed::<PluginsResponse>(plugins::list(&state.home, &config), "plugins") {
                Ok(view) => envelope::ok(view, &req_id.0),
                Err(error) => error.response(&req_id.0),
            }
        }
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/plugins` (admin): install from a local directory.
pub async fn install(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    payload: Result<Json<PluginInstallBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let config = match config(&state) {
        Ok(config) => config,
        Err(error) => return error.response(&req_id.0),
    };
    match plugins::install(&state.home, &config, &body.source_dir) {
        Ok(view) => match typed::<PluginsResponse>(view, "plugin install") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}

/// `PATCH /api/v1/plugins/{id}` (admin): enable or disable.
pub async fn enable(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<PluginEnableBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let config = match config(&state) {
        Ok(config) => config,
        Err(error) => return error.response(&req_id.0),
    };
    match plugins::set(&state.home, &config, &id, body.enabled) {
        Ok(view) => match typed::<PluginsResponse>(view, "plugin update") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v1/plugins/{id}` (admin): uninstall.
pub async fn remove(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let config = match config(&state) {
        Ok(config) => config,
        Err(error) => return error.response(&req_id.0),
    };
    match plugins::remove(&state.home, &config, &id) {
        Ok(view) => match typed::<PluginsResponse>(view, "plugin remove") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}
