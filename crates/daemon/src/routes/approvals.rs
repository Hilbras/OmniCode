//! Pending approvals list and response routes.

use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::response::Response;
use axum::{Extension, Json};
use omnicode_sdk::approvals::{ApprovalDecision, ApprovalResponse};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::routes::require;
use crate::state::DaemonState;

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ApprovalBody {
    pub decision: String,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `GET /api/v1/approvals` (read): pending approval views.
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    envelope::ok(
        json!({ "approvals": state.sessions.broker().pending_approvals() }),
        &req_id.0,
    )
}

/// `POST /api/v1/approvals/{id}` (interactive): first decision wins.
pub async fn respond(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<ApprovalBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let decision = match body.decision.as_str() {
        "allow" => ApprovalDecision::Allow,
        "allow_session" => ApprovalDecision::AllowSession,
        "deny" => ApprovalDecision::Deny,
        other => {
            return ApiError::new(
                ApiErrorCode::InvalidRequest,
                format!("decision must be 'allow', 'allow_session' or 'deny', got '{other}'"),
            )
            .response(&req_id.0);
        }
    };
    let response = ApprovalResponse {
        decision,
        reason: body.reason,
    };
    match state
        .sessions
        .broker()
        .respond_approval(&id, response, &auth.identity)
    {
        Ok(view) => envelope::ok(json!({ "resolved": true, "approval": view }), &req_id.0),
        Err(error) => error.into_api("approval").response(&req_id.0),
    }
}
