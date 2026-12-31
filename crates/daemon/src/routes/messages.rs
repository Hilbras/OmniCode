//! Paged transcript route (`/api/v1/sessions/{id}/messages|transcript`).

use std::sync::Arc;

use axum::Extension;
use axum::extract::rejection::QueryRejection;
use axum::extract::{Path as AxumPath, Query, State};
use axum::response::Response;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::admission::RequestId;
use crate::auth::{AuthExtract, Grant};
use crate::envelope;
use crate::error::{ApiError, ApiErrorCode};
use crate::routes::{parse_query, require};
use crate::service::map_sdk_error;
use crate::state::DaemonState;
use omnicode_sdk::EventFilter;
use omnicode_sdk::events::SdkEvent;

const DEFAULT_LIMIT: usize = 100;
const MAX_LIMIT: usize = 500;

#[derive(Debug, Deserialize, Default, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MessagesQuery {
    #[serde(default)]
    pub after_seq: Option<u64>,
    #[serde(default)]
    pub limit: Option<usize>,
}

pub(crate) fn transcript_entry(event: &SdkEvent) -> Option<Value> {
    let payload = &event.payload;
    let text = |key: &str| {
        payload
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let (role, text) = match event.kind.as_str() {
        "prompt_submitted" | "prompt_steered" | "steer_delivered" => ("user", text("text")),
        "assistant_message" => ("assistant", text("text")),
        "tool_call" => {
            let names = payload
                .get("calls")
                .and_then(Value::as_array)
                .map(|calls| {
                    calls
                        .iter()
                        .filter_map(|call| call.get("name").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join(", ")
                })
                .unwrap_or_default();
            ("tool", names)
        }
        "tool_result" => ("tool", text("output")),
        "approval_decided" => ("system", text("decision")),
        "note" => ("system", String::new()),
        "compaction_applied" => (
            "system",
            payload
                .get("summary")
                .or_else(|| payload.get("context_summary"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string(),
        ),
        "budget_reached" => ("system", format!("budget reached: {}", text("limit"))),
        _ => return None,
    };
    Some(json!({
        "seq": event.seq,
        "kind": event.kind,
        "role": role,
        "ts": event.ts,
        "text": text,
        "payload": payload,
    }))
}

/// `GET /api/v1/sessions/{id}/messages` (alias `/transcript`), read grant.
pub async fn messages(
    State(state): State<Arc<DaemonState>>,
    Extension(req_id): Extension<RequestId>,
    AuthExtract(auth): AuthExtract,
    AxumPath(id): AxumPath<String>,
    query: Result<Query<MessagesQuery>, QueryRejection>,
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
    let after_seq = query.after_seq.unwrap_or(0);
    let runtime = match state.sessions.runtime(&id) {
        Ok(runtime) => runtime,
        Err(error) => return error.response(&req_id.0),
    };
    let events = match runtime.handle.events_after(after_seq, &EventFilter::all()) {
        Ok(events) => events,
        Err(error) => return map_sdk_error(error).response(&req_id.0),
    };
    let mut entries = Vec::new();
    let mut has_more = false;
    for event in &events {
        let Some(entry) = transcript_entry(event) else {
            continue;
        };
        if entries.len() >= limit {
            has_more = true;
            break;
        }
        entries.push(entry);
    }
    let next_after = entries
        .last()
        .and_then(|entry| entry.get("seq"))
        .and_then(Value::as_u64)
        .unwrap_or(after_seq);
    let last_seq = runtime.handle.last_seq().unwrap_or(0);
    envelope::ok(
        json!({
            "session_id": id,
            "entries": entries,
            "next_after": next_after,
            "has_more": has_more,
            "last_seq": last_seq,
        }),
        &req_id.0,
    )
}
