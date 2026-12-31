//! Router assembly: `/api/v1` and `/api/v2` skeletons, public bootstrap/health,
//! admission middleware and JSON fallbacks for unknown routes/methods.

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::middleware;
use axum::response::Response;
use axum::routing::{get, post};
use axum::{Extension, Router};

use crate::admission::{RequestId, middleware as admission_middleware};
use crate::error::{ApiError, ApiErrorCode};
use crate::state::DaemonState;

pub mod auth;
pub mod bootstrap;
pub mod meta;

/// Build the full daemon router with admission layers applied.
pub fn router(state: Arc<DaemonState>) -> Router {
    let v1 = Router::new()
        .route("/meta", get(meta::meta))
        .route("/version", get(meta::version))
        .route("/health", get(meta::health))
        .route("/auth/exchange", post(auth::exchange))
        .route("/auth/session", get(auth::session))
        .route("/auth/logout", post(auth::logout))
        .route("/shutdown", post(meta::shutdown));
    let v2 = Router::new().route("/meta", get(meta::meta_v2));
    let body_limit = state.max_body_bytes;
    Router::new()
        .route("/", get(bootstrap::root))
        .route("/healthz", get(meta::health))
        .nest("/api/v1", v1)
        .nest("/api/v2", v2)
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
        .layer(DefaultBodyLimit::max(body_limit))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            admission_middleware,
        ))
        .with_state(state)
}

async fn not_found(Extension(req_id): Extension<RequestId>) -> Response {
    ApiError::new(ApiErrorCode::NotFound, "route not found").response(&req_id.0)
}

async fn method_not_allowed(Extension(req_id): Extension<RequestId>) -> Response {
    ApiError::new(ApiErrorCode::MethodNotAllowed, "method not allowed").response(&req_id.0)
}
