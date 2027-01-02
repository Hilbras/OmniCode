//! Advanced parity routes (WEB-03): pending queue, manual compact, goal
//! controls, `/btw` side questions and the derived workspace list.

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path as AxumPath, State};
use axum::response::Response;
use axum::{Extension, Json};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{
    EventResponse, GoalResponse, QueueItemView, QueueListResponse, RuntimeView, WorkspaceView,
    WorkspacesResponse,
};
use crate::routes::require;
use crate::service::{fs, map_sdk_error, settings};
use crate::state::DaemonState;

fn string_value<T: serde::Serialize>(value: &T) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// `GET /api/v1/sessions/{id}/queue` (read): pending durable inbox items.
pub async fn queue_list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match runtime.handle.inbox_pending() {
        Ok(items) => {
            let items = items
                .into_iter()
                .map(|item| QueueItemView {
                    item_id: item.item_id,
                    kind: item.kind.as_str().to_string(),
                    text: item.text,
                    payload: item.payload,
                    resume: item.resume,
                    seq: item.seq,
                    status: string_value(&item.status),
                    delivered_seq: item.delivered_seq,
                })
                .collect();
            envelope::ok(QueueListResponse { items }, &req_id.0)
        }
        Err(error) => map_sdk_error(error).response(&req_id.0),
    }
}

/// Body of `POST /sessions/{id}/compact`.
#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CompactBody {
    #[serde(default)]
    pub instruction: Option<String>,
}

/// `POST /api/v1/sessions/{id}/compact` (interactive): manual compaction.
pub async fn compact(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<CompactBody>, JsonRejection>,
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
    let handle = runtime.handle.clone();
    let instruction = body.instruction;
    let result = tokio::task::spawn_blocking(move || {
        handle.compact_with_instruction(instruction.as_deref())
    })
    .await;
    match result {
        Ok(Ok(event)) => envelope::ok(EventResponse { event }, &req_id.0),
        Ok(Err(error)) => map_sdk_error(error).response(&req_id.0),
        Err(error) => ApiError::new(
            ApiErrorCode::Internal,
            format!("compact task failed: {error}"),
        )
        .response(&req_id.0),
    }
}

/// Body of `POST /sessions/{id}/goal`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GoalCreateBody {
    pub objective: String,
    #[serde(default)]
    pub completion_criterion: Option<String>,
    #[serde(default)]
    pub replace: Option<bool>,
}

/// Body of `PATCH /sessions/{id}/goal`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GoalActionBody {
    /// `pause` | `resume` | `cancel` | `block`
    pub action: String,
    #[serde(default)]
    pub reason: Option<String>,
}

/// `GET /api/v1/sessions/{id}/goal` (read).
pub async fn goal_get(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match runtime.handle.goal() {
        Ok(goal) => envelope::ok(GoalResponse { goal }, &req_id.0),
        Err(error) => map_sdk_error(error).response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/goal` (interactive): create/replace a goal.
pub async fn goal_create(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<GoalCreateBody>, JsonRejection>,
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
    match runtime.handle.create_goal(
        &body.objective,
        body.completion_criterion.as_deref(),
        body.replace.unwrap_or(false),
    ) {
        Ok(goal) => envelope::ok(GoalResponse { goal: Some(goal) }, &req_id.0),
        Err(error) => map_sdk_error(error).response(&req_id.0),
    }
}

/// `PATCH /api/v1/sessions/{id}/goal` (interactive): pause/resume/cancel/block.
pub async fn goal_action(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<GoalActionBody>, JsonRejection>,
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
    let handle = &runtime.handle;
    let result = match body.action.as_str() {
        "pause" => handle.pause_goal(body.reason.as_deref()).map(Some),
        "resume" => handle.resume_goal().map(Some),
        "cancel" => handle.cancel_goal().and_then(|_| handle.goal()),
        "block" => {
            let reason = body.reason.as_deref().unwrap_or("blocked from the web UI");
            handle.block_goal(reason).map(Some)
        }
        other => {
            return ApiError::new(
                ApiErrorCode::InvalidRequest,
                format!("action must be pause, resume, cancel or block (got '{other}')"),
            )
            .response(&req_id.0);
        }
    };
    match result {
        Ok(goal) => envelope::ok(GoalResponse { goal }, &req_id.0),
        Err(error) => map_sdk_error(error).response(&req_id.0),
    }
}

/// Body of `POST /sessions/{id}/btw`.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct BtwBody {
    pub prompt: String,
}

/// `POST /api/v1/sessions/{id}/btw` (interactive): read-only side question.
pub async fn btw(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<BtwBody>, JsonRejection>,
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
    let config = match settings::load_config(&state.home) {
        Ok(layered) => layered.effective,
        Err(error) => return error.response(&req_id.0),
    };
    let cwd = fs::workspace_dir(&runtime.handle.meta().work_dir, &state.home);
    let handle = runtime.handle.clone();
    let prompt = body.prompt;
    let result = tokio::task::spawn_blocking(move || {
        omnicode_sdk::btw::ask_side_question(&handle, &config, &cwd, &prompt)
    })
    .await;
    match result {
        Ok(Ok(answer)) => envelope::ok(answer, &req_id.0),
        Ok(Err(error)) => map_sdk_error(error).response(&req_id.0),
        Err(error) => ApiError::new(ApiErrorCode::Internal, format!("btw task failed: {error}"))
            .response(&req_id.0),
    }
}

/// `GET /api/v1/workspaces` (read): derived distinct workspace directories.
pub async fn workspaces(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let metas = match state.sessions.harness().list_sessions() {
        Ok(metas) => metas,
        Err(error) => return map_sdk_error(error).response(&req_id.0),
    };
    let mut grouped: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for meta in metas {
        let archived = state
            .sessions
            .harness()
            .session_is_archived(&meta.id)
            .unwrap_or(false);
        let entry = grouped.entry(meta.work_dir).or_default();
        entry.0 += 1;
        if archived {
            entry.1 += 1;
        }
    }
    let workspaces = grouped
        .into_iter()
        .map(
            |(work_dir, (session_count, archived_count))| WorkspaceView {
                work_dir,
                session_count,
                archived_count,
            },
        )
        .collect();
    envelope::ok(WorkspacesResponse { workspaces }, &req_id.0)
}

/// `GET /api/v1/sessions/{id}/runtime` (read): the session's live flags.
pub async fn runtime(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    envelope::ok(
        RuntimeView {
            session_id: runtime.id.clone(),
            prompt_running: runtime.is_prompt_running(),
            permission_mode: runtime.handle.permission_mode(),
            plan_mode: runtime.handle.plan_mode(),
            last_seq: runtime.handle.last_seq().ok(),
        },
        &req_id.0,
    )
}
