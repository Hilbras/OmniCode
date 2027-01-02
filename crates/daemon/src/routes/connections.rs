//! Connections route (spec 0025e R52): one read-only status view of the
//! providers, MCP servers and managed account the daemon can reach.

use std::sync::Arc;

use axum::Extension;
use axum::extract::State;
use axum::response::Response;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::models::ConnectionsResponse;
use crate::routes::{require, typed};
use crate::service::{connections, settings};
use crate::state::DaemonState;

/// `GET /api/v1/connections` (read).
pub async fn status(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    match settings::load_config(&state.home) {
        Ok(layered) => match typed::<ConnectionsResponse>(
            connections::status(&layered, &state.home),
            "connections",
        ) {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}
