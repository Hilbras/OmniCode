//! Health, version, meta and shutdown routes.

use std::sync::Arc;

use axum::Extension;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Response;
use serde_json::{Value, json};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::models::CapabilitiesView;
use crate::state::DaemonState;

pub fn version_json() -> Value {
    json!({
        "package": env!("CARGO_PKG_VERSION"),
        "protocol": omnicode_protocol::PROTOCOL_VERSION,
        "wire": omnicode_protocol::WIRE_VERSION,
    })
}

/// `GET /healthz` and `GET /api/v1/health` (public).
pub async fn health(Extension(req_id): Extension<RequestId>) -> Response {
    envelope::ok(
        json!({ "status": "ok", "service": "omnicode-daemon" }),
        &req_id.0,
    )
}

/// `GET /api/v1/version` (read grant).
pub async fn version(
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(error) = auth.require(Grant::Read) {
        return error.response(&req_id.0);
    }
    envelope::ok(version_json(), &req_id.0)
}

/// `GET /api/v1/meta` (read grant): identity, grant, version and home.
pub async fn meta(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(error) = auth.require(Grant::Read) {
        return error.response(&req_id.0);
    }
    envelope::ok(
        json!({
            "version": version_json(),
            "api": { "v1": true, "v2": true },
            "home": state.home.display().to_string(),
            "identity": auth.identity,
            "grant": auth.grant.as_str(),
            "credential": auth.kind.as_str(),
            "started_at_ms": state.started_at_ms,
            "capabilities": CapabilitiesView {
                terminals: true,
                plugins: true,
                mcp: true,
                account: true,
                compact: true,
                goals: true,
                btw: true,
                browser: false,
                remote_control: false,
                web_ui: state.web_assets.is_some(),
            },
        }),
        &req_id.0,
    )
}

/// `GET /api/v2/meta` — v2 routing skeleton (read grant).
pub async fn meta_v2(
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(error) = auth.require(Grant::Read) {
        return error.response(&req_id.0);
    }
    envelope::ok(
        json!({ "api_version": "v2", "version": version_json() }),
        &req_id.0,
    )
}

/// `POST /api/v1/shutdown` (admin grant): acknowledge, then stop gracefully.
pub async fn shutdown(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(error) = auth.require(Grant::Admin) {
        return error.response(&req_id.0);
    }
    let shutdown = state.shutdown.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        shutdown.trigger();
    });
    envelope::ok_status(
        StatusCode::ACCEPTED,
        json!({ "shutting_down": true }),
        &req_id.0,
    )
}
