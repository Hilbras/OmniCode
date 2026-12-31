//! Pending questions list and answer routes.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::response::Response;
use axum::{Extension, Json};
use omnicode_sdk::approvals::QuestionAnswer;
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
pub struct AnswerBody {
    #[serde(default)]
    pub answers: Option<BTreeMap<String, String>>,
    #[serde(default)]
    pub dismissed: Option<bool>,
}

/// `GET /api/v1/questions` (read): pending question views.
pub async fn list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    envelope::ok(
        json!({ "questions": state.sessions.broker().pending_questions() }),
        &req_id.0,
    )
}

/// `POST /api/v1/questions/{id}` (interactive): first answer wins.
pub async fn respond(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<AnswerBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let answer = if body.dismissed == Some(true) {
        QuestionAnswer::Dismissed
    } else if let Some(answers) = body.answers {
        QuestionAnswer::Answered(answers)
    } else {
        return ApiError::new(
            ApiErrorCode::InvalidRequest,
            "provide 'answers' or 'dismissed: true'",
        )
        .response(&req_id.0);
    };
    match state
        .sessions
        .broker()
        .respond_question(&id, answer, &auth.identity)
    {
        Ok(view) => envelope::ok(json!({ "resolved": true, "question": view }), &req_id.0),
        Err(error) => error.into_api("question").response(&req_id.0),
    }
}
