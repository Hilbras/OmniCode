//! Search route (spec 0025e R45): session/global search over the kernel index
//! with the live tail of open sessions, the same layer `omnicode session
//! search` and the `Search` tool use.

use std::sync::Arc;

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Query, State};
use axum::response::Response;
use omnicode_sdk::search::{SearchKind, SearchLimits, SearchQuery};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::models::{SearchParams, SearchResponse};
use crate::routes::{parse_query, require};
use crate::state::DaemonState;

fn parse_kind(raw: &str) -> Result<SearchKind, ApiError> {
    SearchKind::parse(raw).ok_or_else(|| {
        ApiError::new(
            ApiErrorCode::InvalidRequest,
            format!("kind must be user, assistant or tool (got '{raw}')"),
        )
    })
}

/// `GET /api/v1/search` (read).
pub async fn search(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    search: Result<Query<SearchParams>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let params = match parse_query(search, &req_id.0) {
        Ok(params) => params,
        Err(response) => return response,
    };
    let Some(text) = params
        .text
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
    else {
        return ApiError::new(ApiErrorCode::InvalidRequest, "text is required").response(&req_id.0);
    };
    let mut query = SearchQuery::new(text);
    query.session_id = params.session_id.clone();
    query.agent_id = params.agent_id.clone();
    query.project = params.project.clone();
    query.since_ms = params.since_ms;
    query.until_ms = params.until_ms;
    query.offset = params.offset.unwrap_or(0);
    query.limit = params.limit.unwrap_or(20).clamp(1, 100);
    if let Some(raw) = params.kind.as_deref() {
        match parse_kind(raw) {
            Ok(kind) => query.kind = Some(kind),
            Err(error) => return error.response(&req_id.0),
        }
    }
    // A session-scoped search goes through its handle so unindexed live-tail
    // events of that open session are merged; the global form is index-only.
    let page = match query.session_id.as_deref() {
        Some(session_id) => match state.sessions.runtime(session_id) {
            Ok(runtime) => runtime
                .handle
                .search_sessions_with(&query, SearchLimits::default()),
            Err(error) => return error.response(&req_id.0),
        },
        None => state
            .sessions
            .harness()
            .search_sessions_with(&query, SearchLimits::default()),
    };
    match page.map_err(crate::service::map_sdk_error) {
        Ok(page) => envelope::ok(
            SearchResponse {
                query: text.to_string(),
                hits: page
                    .hits
                    .iter()
                    .filter_map(|hit| serde_json::to_value(hit).ok())
                    .collect(),
                total: page.total,
                has_more: page.has_more,
                complete: page.complete,
                reason: page.reason,
                offset: page.offset,
                limit: page.limit,
                live_tail: page.live_tail,
            },
            &req_id.0,
        ),
        Err(error) => error.response(&req_id.0),
    }
}
