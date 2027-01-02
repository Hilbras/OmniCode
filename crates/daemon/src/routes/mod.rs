//! Router assembly: `/api/v1` and `/api/v2` routes, public bootstrap/health,
//! admission middleware and JSON fallbacks for unknown routes/methods.

use std::sync::Arc;

use axum::extract::rejection::QueryRejection;
use axum::extract::{DefaultBodyLimit, Query};
use axum::middleware;
use axum::response::Response;
use axum::routing::{get, patch, post};
use axum::{Extension, Router};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::admission::{RequestId, middleware as admission_middleware};
use crate::auth::{AuthContext, Grant};
use crate::error::{ApiError, ApiErrorCode};
use crate::state::DaemonState;

pub mod account;
pub mod approvals;
pub mod auth;
pub mod bootstrap;
pub mod config;
pub mod connections;
pub mod debug;
pub mod events;
pub mod fs;
pub mod gui;
pub mod mcp;
pub mod messages;
pub mod meta;
pub mod parity;
pub mod plugins;
pub mod prompts;
pub mod providers;
pub mod questions;
pub mod search;
pub mod sessions;
pub mod skills;
pub mod surfaces;
pub mod terminals;
pub mod tools;
pub mod uploads;
pub mod workspaces;
pub mod ws;
mod ws_actions;
mod ws_terminal;

/// Require a grant or render the `403 forbidden_grant` envelope.
pub(crate) fn require(
    auth: &AuthContext,
    request_id: &str,
    required: Grant,
) -> Result<(), Response> {
    auth.require(required)
        .map_err(|error| error.response(request_id))
}

/// Convert a route value into its typed response model without panicking.
pub(crate) fn typed<T: DeserializeOwned>(value: Value, what: &str) -> Result<T, ApiError> {
    serde_json::from_value(value).map_err(|error| {
        ApiError::new(
            ApiErrorCode::Internal,
            format!("{what} response drifted from its model: {error}"),
        )
    })
}

/// Parse query parameters, mapping rejections to `400 invalid_request`.
pub(crate) fn parse_query<T: DeserializeOwned>(
    payload: Result<Query<T>, QueryRejection>,
    request_id: &str,
) -> Result<T, Response> {
    match payload {
        Ok(Query(value)) => Ok(value),
        Err(_) => Err(
            ApiError::new(ApiErrorCode::InvalidRequest, "invalid query parameters")
                .response(request_id),
        ),
    }
}

/// Build the full daemon router with admission layers applied.
pub fn router(state: Arc<DaemonState>) -> Router {
    let v1 = Router::new()
        .route("/meta", get(meta::meta))
        .route("/version", get(meta::version))
        .route("/health", get(meta::health))
        .route("/auth/exchange", post(auth::exchange))
        .route("/auth/session", get(auth::session))
        .route("/auth/logout", post(auth::logout))
        .route("/shutdown", post(meta::shutdown))
        .route("/sessions", get(sessions::list).post(sessions::create))
        .route("/sessions/import", post(sessions::import_session))
        .route(
            "/sessions/{id}",
            get(sessions::get)
                .patch(sessions::patch)
                .delete(sessions::delete),
        )
        .route("/sessions/{id}/archive", post(sessions::archive))
        .route("/sessions/{id}/restore", post(sessions::restore))
        .route("/sessions/{id}/fork", post(sessions::fork))
        .route("/sessions/{id}/undo", post(sessions::undo))
        .route("/sessions/{id}/export", get(sessions::export))
        .route(
            "/sessions/{id}/lease",
            post(prompts::acquire_lease).delete(prompts::release_lease),
        )
        .route("/sessions/{id}/prompt", post(prompts::prompt))
        .route("/sessions/{id}/steer", post(prompts::steer))
        .route("/sessions/{id}/cancel", post(prompts::cancel))
        .route(
            "/sessions/{id}/queue",
            get(parity::queue_list).post(prompts::queue),
        )
        .route("/sessions/{id}/compact", post(parity::compact))
        .route(
            "/sessions/{id}/goal",
            get(parity::goal_get)
                .post(parity::goal_create)
                .patch(parity::goal_action),
        )
        .route("/sessions/{id}/btw", post(parity::btw))
        .route("/workspaces", get(parity::workspaces))
        .route("/account", get(account::status))
        .route("/account/logout", post(account::logout))
        .route("/account/login/api-key", post(account::login_api_key))
        .route("/account/login/device", post(account::login_device_start))
        .route("/account/login/{id}", get(account::login_status))
        .route("/account/userinfo", get(account::userinfo))
        .route("/account/usage", get(account::usage))
        .route("/sessions/{id}/messages", get(messages::messages))
        .route("/sessions/{id}/transcript", get(messages::messages))
        .route("/sessions/{id}/events", get(events::events))
        .route("/approvals", get(approvals::list))
        .route("/approvals/{id}", post(approvals::respond))
        .route("/questions", get(questions::list))
        .route("/questions/{id}", post(questions::respond))
        .route("/ws/ticket", post(ws::ticket))
        .route("/config", get(config::get).put(config::put))
        .route("/models", get(providers::models))
        .route("/models/refresh", post(providers::refresh))
        .route("/providers", get(providers::list).post(providers::add))
        .route(
            "/providers/{id}",
            patch(providers::update).delete(providers::remove),
        )
        .route(
            "/providers/{id}/models",
            get(providers::known_models).post(providers::discover),
        )
        .route("/providers/{id}/check", post(providers::check))
        .route("/skills", get(skills::list))
        .route("/skills/{name}", get(skills::detail))
        .route("/skills/{name}/activate", post(skills::activate))
        .route("/tools", get(tools::list))
        .route("/search", get(search::search))
        .route("/terminals", get(terminals::list).post(terminals::create))
        .route(
            "/terminals/{id}",
            get(terminals::get).delete(terminals::close),
        )
        .route("/terminals/{id}/rows", get(terminals::rows))
        .route("/terminals/{id}/replay", get(terminals::replay))
        .route("/terminals/{id}/input", post(terminals::input))
        .route("/terminals/{id}/resize", post(terminals::resize))
        .route("/terminals/{id}/title", post(terminals::title))
        .route("/terminals/{id}/tickets", post(terminals::ticket))
        .route("/terminals/{id}/attach", post(terminals::attach))
        .route("/terminals/{id}/promote", post(terminals::promote))
        .route("/terminals/{id}/detach", post(terminals::detach))
        .route("/connections", get(connections::status))
        .route("/plugins", get(plugins::list).post(plugins::install))
        .route(
            "/plugins/{id}",
            patch(plugins::enable).delete(plugins::remove),
        )
        .route("/gui/state", get(gui::get_state).put(gui::put_state))
        .route(
            "/gui/state/{key}",
            get(gui::get_key).put(gui::put_key).delete(gui::delete_key),
        )
        .route("/debug/subsystems", get(debug::subsystems))
        .route("/debug/paths", get(debug::paths))
        .route("/debug/interactions", get(debug::interactions))
        .route("/debug/models", get(debug::model))
        .route("/debug/sessions/{id}/events", get(debug::events))
        .route("/debug/sessions/{id}/transcript", get(debug::transcript))
        .route("/sessions/{id}/memory", get(surfaces::memory_list))
        .route("/sessions/{id}/memory/{memory}", get(surfaces::memory_get))
        .route(
            "/sessions/{id}/memory/{memory}/confirm",
            post(surfaces::memory_confirm),
        )
        .route(
            "/sessions/{id}/memory/{memory}/forget",
            post(surfaces::memory_forget),
        )
        .route("/sessions/{id}/tasks", get(surfaces::task_list))
        .route(
            "/sessions/{id}/tasks/{task}/stop",
            post(surfaces::task_stop),
        )
        .route(
            "/sessions/{id}/cron",
            get(surfaces::cron_list).post(surfaces::cron_add),
        )
        .route(
            "/sessions/{id}/cron/{job}",
            axum::routing::delete(surfaces::cron_remove),
        )
        .route("/sessions/{id}/history", get(surfaces::history))
        .route("/sessions/{id}/history/{turn}", get(surfaces::history_turn))
        .route(
            "/sessions/{id}/history/{turn}/restore",
            post(surfaces::history_restore),
        )
        .route("/sessions/{id}/runtime", get(parity::runtime))
        .route(
            "/sessions/{id}/workspaces",
            get(workspaces::list)
                .post(workspaces::add)
                .delete(workspaces::remove),
        )
        .route("/sessions/{id}/fs", get(fs::list))
        .route("/sessions/{id}/fs/file", get(fs::read).put(fs::write))
        .route(
            "/sessions/{id}/uploads",
            get(uploads::list).post(uploads::add),
        )
        .route("/sessions/{id}/uploads/{upload}", get(uploads::download));
    let v2 = Router::new()
        .route("/meta", get(meta::meta_v2))
        .route("/sessions", get(sessions::list))
        .route("/sessions/{id}/archive", post(sessions::archive))
        .route("/sessions/{id}/restore", post(sessions::restore))
        .route("/mcp", get(mcp::list).post(mcp::add))
        .route("/mcp/{name}", patch(mcp::update).delete(mcp::remove))
        .route("/mcp/{name}/test", post(mcp::test))
        .route(
            "/mcp/{name}/auth",
            get(mcp::auth_status)
                .post(mcp::auth_start)
                .delete(mcp::auth_revoke),
        );
    let body_limit = state.max_body_bytes;
    Router::new()
        .route("/", get(crate::web::root))
        .route("/healthz", get(meta::health))
        .route("/ws", get(ws::ws_handler))
        .nest("/api/v1", v1)
        .nest("/api/v2", v2)
        .fallback(crate::web::fallback)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(DefaultBodyLimit::max(body_limit))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            admission_middleware,
        ))
        .with_state(state)
}

async fn method_not_allowed(Extension(req_id): Extension<RequestId>) -> Response {
    ApiError::new(ApiErrorCode::MethodNotAllowed, "method not allowed").response(&req_id.0)
}
