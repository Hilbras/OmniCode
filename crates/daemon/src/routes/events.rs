//! Raw event cursor route (`/api/v1/sessions/{id}/events`).

use std::sync::Arc;

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path as AxumPath, Query, State};
use axum::response::Response;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::routes::{parse_query, require};
use crate::service::map_sdk_error;
use crate::state::DaemonState;
use omnicode_sdk::EventFilter;

const DEFAULT_LIMIT: usize = 200;
const MAX_LIMIT: usize = 1000;

#[derive(Debug, Deserialize, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EventsQuery {
    #[serde(default)]
    pub after: Option<u64>,
    #[serde(default)]
    pub limit: Option<usize>,
    #[serde(default)]
    pub kinds: Option<String>,
}

/// `GET /api/v1/sessions/{id}/events?after=N&limit=N&kinds=a,b` (read).
pub async fn events(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<EventsQuery>, QueryRejection>,
) -> Response {
    if let Err(response) = require(&auth, &req_id.0, Grant::Read) {
        return response;
    }
    let query = match parse_query(query, &req_id.0) {
        Ok(query) => query,
        Err(response) => return response,
    };
    let limit = match query.limit.unwrap_or(DEFAULT_LIMIT) {
        0 => {
            return ApiError::new(ApiErrorCode::InvalidRequest, "limit must be at least 1")
                .response(&req_id.0);
        }
        limit => limit.min(MAX_LIMIT),
    };
    let after = query.after.unwrap_or(0);
    let kinds: Vec<String> = query
        .kinds
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .filter(|kind| !kind.is_empty())
        .map(str::to_string)
        .collect();
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    let mut events = match runtime.handle.events_after(after, &EventFilter { kinds }) {
        Ok(events) => events,
        Err(error) => return map_sdk_error(error).response(&req_id.0),
    };
    let has_more = events.len() > limit;
    if has_more {
        events.truncate(limit);
    }
    let next_after = events.last().map(|event| event.seq).unwrap_or(after);
    let last_seq = match runtime.handle.last_seq() {
        Ok(seq) => seq,
        Err(error) => return map_sdk_error(error).response(&req_id.0),
    };
    envelope::ok(
        json!({
            "session_id": id,
            "events": events,
            "next_after": next_after,
            "has_more": has_more,
            "last_seq": last_seq,
        }),
        &req_id.0,
    )
}
