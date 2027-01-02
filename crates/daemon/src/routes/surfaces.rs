//! Memory, task, cron and history routes (spec 0025e R46–R49) for one
//! session, delegating to the SDK helpers the tools and the TUI use.

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{
    CronAddBody, CronDeletedResponse, CronListResponse, HistoryQuery, HistoryResponse,
    HistoryRestoreResponse, HistoryTurnResponse, MemoryConfirmBody, MemoryForgetBody,
    MemoryListQuery, MemoryListResponse, MemoryMutationResponse, MemoryRecordResponse, TaskQuery,
    TaskStopResponse, TasksResponse,
};
use crate::routes::{parse_query, require, typed};
use crate::service::{settings, surfaces};
use crate::state::DaemonState;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Path as AxumPath, Query, State};
use axum::response::Response;
use axum::{Extension, Json};
use omnicode_sdk::tools::CronJobView;
use std::sync::Arc;
/// Config + the session's work dir (home when unset).
struct Scope {
    config: omnicode_config::Config,
    work_dir: std::path::PathBuf,
}

fn scope(state: &DaemonState, id: &str) -> Result<Scope, ApiError> {
    let runtime = state.sessions.runtime(id)?;
    let work_dir = crate::service::fs::workspace_dir(&runtime.handle.meta().work_dir, &state.home);
    Ok(Scope {
        config: settings::load_config(&state.home)?.effective,
        work_dir,
    })
}

fn now_ms() -> i64 {
    crate::state::now_ms()
}
/// `GET /api/v1/sessions/{id}/memory` (read).
pub async fn memory_list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<MemoryListQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let scope = match scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::memories(
        &scope.config,
        &state.home,
        &scope.work_dir,
        Some(&id),
        query.scope.as_deref(),
        query.status.as_deref(),
        query.limit,
    ) {
        Ok((view, _enabled)) => match typed::<MemoryListResponse>(view, "memory list") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}
/// `GET /api/v1/sessions/{id}/memory/{memory}` (read).
pub async fn memory_get(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath((id, memory)): AxumPath<(String, String)>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let scope = match scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::memory(
        &scope.config,
        &state.home,
        &scope.work_dir,
        Some(&id),
        &memory,
    ) {
        Ok(view) => match typed::<MemoryRecordResponse>(view, "memory") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}
/// `POST /api/v1/sessions/{id}/memory/{memory}/confirm` (interactive).
pub async fn memory_confirm(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath((id, memory)): AxumPath<(String, String)>,
    payload: Result<Json<MemoryConfirmBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    if let Err(response) = envelope::parse_json(payload, &req_id.0) {
        return response;
    }
    let scope = match scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::confirm(
        &scope.config,
        &state.home,
        &scope.work_dir,
        Some(&id),
        &memory,
        now_ms(),
    ) {
        Ok(view) => match typed::<MemoryMutationResponse>(view, "memory confirm") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}
/// `POST /api/v1/sessions/{id}/memory/{memory}/forget` (interactive).
pub async fn memory_forget(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath((id, memory)): AxumPath<(String, String)>,
    payload: Result<Json<MemoryForgetBody>, JsonRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let body = match envelope::parse_json(payload, &req_id.0) {
        Ok(body) => body,
        Err(response) => return response,
    };
    let scope = match scope(&state, &id) {
        Ok(scope) => scope,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::forget(
        &scope.config,
        &state.home,
        &scope.work_dir,
        Some(&id),
        &memory,
        body.reason.as_deref(),
        now_ms(),
    ) {
        Ok(view) => match typed::<MemoryMutationResponse>(view, "memory forget") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}
/// `GET /api/v1/sessions/{id}/tasks` (read).
pub async fn task_list(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<TaskQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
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
    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    match surfaces::tasks(
        &config,
        &runtime.handle,
        query.active_only.unwrap_or(false),
        limit,
    ) {
        Ok(view) => match typed::<TasksResponse>(view, "task list") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/tasks/{task}/stop` (interactive).
pub async fn task_stop(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath((id, task)): AxumPath<(String, String)>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let config = match settings::load_config(&state.home) {
        Ok(layered) => layered.effective,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::stop_task(&config, &state.home, &id, &task, "stopped by a client") {
        Ok(stopped) => envelope::ok(TaskStopResponse { stopped }, &req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/sessions/{id}/cron` (read).
pub async fn cron_list(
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
    let config = match settings::load_config(&state.home) {
        Ok(layered) => layered.effective,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::cron_jobs(&config, &runtime.handle) {
        Ok(view) => match typed::<CronListResponse>(view, "cron list") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/cron` (interactive).
pub async fn cron_add(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    payload: Result<Json<CronAddBody>, JsonRejection>,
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
    match surfaces::cron_add(
        &config,
        &runtime.handle,
        &body.schedule,
        &body.prompt,
        body.recurring.unwrap_or(true),
    ) {
        Ok(job) => match typed::<CronJobView>(job, "cron add") {
            Ok(job) => envelope::ok(job, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}

/// `DELETE /api/v1/sessions/{id}/cron/{job}` (interactive).
pub async fn cron_remove(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath((id, job)): AxumPath<(String, String)>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    let config = match settings::load_config(&state.home) {
        Ok(layered) => layered.effective,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::cron_remove(&config, &runtime.handle, &job) {
        Ok(true) => envelope::ok(CronDeletedResponse { deleted: job }, &req_id.0),
        Ok(false) => ApiError::new(ApiErrorCode::NotFound, format!("unknown cron job '{job}'"))
            .response(&req_id.0),
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/sessions/{id}/history` (read).
pub async fn history(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<HistoryQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::history(&runtime.handle, query.limit) {
        Ok(view) => match typed::<HistoryResponse>(view, "history") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}

/// `GET /api/v1/sessions/{id}/history/{turn}` (read): the turn diff.
pub async fn history_turn(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath((id, turn)): AxumPath<(String, u64)>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::history_diff(&runtime.handle, Some(turn), None) {
        Ok(view) => match typed::<HistoryTurnResponse>(view, "history turn") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}

/// `POST /api/v1/sessions/{id}/history/{turn}/restore` (interactive).
pub async fn history_restore(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath((id, turn)): AxumPath<(String, u64)>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Interactive) {
        return response;
    }
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    let config = match settings::load_config(&state.home) {
        Ok(layered) => layered.effective,
        Err(error) => return error.response(&req_id.0),
    };
    match surfaces::history_restore(&config, &runtime.handle, Some(turn), None, false) {
        Ok(view) => match typed::<HistoryRestoreResponse>(view, "history restore") {
            Ok(view) => envelope::ok(view, &req_id.0),
            Err(error) => error.response(&req_id.0),
        },
        Err(error) => error.response(&req_id.0),
    }
}
