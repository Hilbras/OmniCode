//! Settings routes (`/api/v1/config`, spec 0025d R34–R35): the effective
//! layered config with secrets redacted, and a validated patch over the user
//! document that refuses managed sections.

use std::sync::Arc;

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::Response;
use axum::{Extension, Json};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::models::{ConfigPatch, ConfigResponse};
use crate::routes::require;
use crate::service::settings::{self, load_config};
use crate::state::DaemonState;

fn view(home: &std::path::Path) -> Result<ConfigResponse, crate::error::ApiError> {
    let layered = load_config(home)?;
    let sections = crate::routes::typed::<omnicode_config::Config>(
        settings::sections(&layered),
        "config sections",
    )?;
    Ok(ConfigResponse {
        sections,
        managed: layered.managed_sections(),
        user_path: home.join("config.toml").display().to_string(),
        managed_path: layered
            .managed
            .as_ref()
            .map(|managed| managed.path.display().to_string()),
    })
}

/// `GET /api/v1/config` (read): effective sections, redacted; managed sections.
pub async fn get(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match view(&state.home) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `PUT /api/v1/config` (admin): merge `set` and remove `unset` in the user
/// document; managed sections answer `403 managed_policy`.
pub async fn put(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    payload: Result<Json<ConfigPatch>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Admin) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    if let Err(error) = settings::patch_config(&state.home, body.set.as_ref(), &body.unset) {
        return error.response(&req_id.0);
    }
    match view(&state.home) {
        Ok(view) => envelope::ok(view, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}
