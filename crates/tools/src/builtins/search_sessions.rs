//! `SearchSessions` — search past session transcripts through the host search
//! layer (0023b). Supports filters, pagination, browse-around and optional
//! LLM-summarized recall when the host configures `[auxiliary.search_summary]`.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::ports::{SearchRequestView, SearchResponseView};
use crate::registry::Registry;

pub const DESCRIPTION: &str = "Search past session transcripts: user prompts, assistant replies and \
tool outputs. Results include matched snippets, session ids and stable message ids \
(`<session_id>:<seq>`). Filter with session_id (one session), project (workspace directory), kind \
(user/assistant/tool), since/until (ISO date or unix seconds/milliseconds), and paginate with \
offset/limit. Pass `around` with a message id to browse the messages surrounding that point \
instead of searching. Set summarize=true to ask the configured auxiliary model for a short \
synthesis of the matching conversations; the hits are always returned, even when no summary \
model is configured or the call fails.";

const MAX_LIMIT: u64 = 100;
const DEFAULT_LIMIT: u64 = 20;
const MAX_WINDOW: u64 = 20;
const DEFAULT_WINDOW: u64 = 3;

pub struct SearchSessionsTool {
    meta: ToolMeta,
}

impl SearchSessionsTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "SearchSessions",
            DESCRIPTION,
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Keywords to search for (all terms must match)."},
                    "session_id": {"type": "string", "description": "Restrict search to one session id."},
                    "project": {"type": "string", "description": "Restrict to sessions whose workspace directory matches this path."},
                    "kind": {"type": "string", "enum": ["user", "assistant", "tool"], "description": "Only match this role of document."},
                    "since": {"type": "string", "description": "Lower time bound: ISO date (YYYY-MM-DD) or unix seconds/milliseconds."},
                    "until": {"type": "string", "description": "Upper time bound: ISO date or unix seconds/milliseconds."},
                    "offset": {"type": "integer", "minimum": 0, "description": "Leading hits to skip (default 0)."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum hits to return (default 20)."},
                    "around": {"type": "string", "description": "Message id (`<session_id>:<seq>`) to browse around; query is not required in this mode."},
                    "window": {"type": "integer", "minimum": 1, "maximum": 20, "description": "Messages before/after the target when browsing around (default 3)."},
                    "summarize": {"type": "boolean", "description": "Ask the configured auxiliary model to summarize the matching conversations (default false)."}
                }
            }),
        );
        meta.aliases = vec!["search_sessions".into(), "session_search".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::None;
        meta.max_output_bytes = Some(256 * 1024);
        Self { meta }
    }
}

impl Default for SearchSessionsTool {
    fn default() -> Self {
        Self::new()
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(SearchSessionsTool::new()));
}

#[async_trait]
impl Tool for SearchSessionsTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, _args: &Value) -> ToolAccesses {
        Vec::new()
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(obj) = args.as_object() else {
            return ToolResult::err("SearchSessions expects an object.");
        };
        let query = obj
            .get("query")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim();
        let around = obj
            .get("around")
            .or_else(|| obj.get("message_id"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
        if query.is_empty() && around.is_none() {
            return ToolResult::err("Provide a non-empty 'query' or an 'around' message id.");
        }
        let session_id = optional_string(obj.get("session_id"));
        let project = optional_string(obj.get("project"));
        let kind = match optional_string(obj.get("kind")) {
            Some(raw) => match canonical_kind(&raw) {
                Some(kind) => Some(kind.to_string()),
                None => {
                    return ToolResult::err(format!(
                        "kind must be one of user, assistant, tool; got '{raw}'"
                    ));
                }
            },
            None => None,
        };
        let since = match time_arg(obj.get("since")) {
            Ok(value) => value,
            Err(message) => return ToolResult::err(message),
        };
        let until = match time_arg(obj.get("until")) {
            Ok(value) => value,
            Err(message) => return ToolResult::err(message),
        };
        let offset = match nonneg_arg(obj.get("offset"), 0, usize::MAX as u64, "offset") {
            Ok(value) => value as usize,
            Err(message) => return ToolResult::err(message),
        };
        let limit = match optional_int(obj.get("limit"), "limit") {
            Ok(None) => DEFAULT_LIMIT as usize,
            Ok(Some(value)) if (1..=MAX_LIMIT).contains(&value) => value as usize,
            Ok(Some(_)) => return ToolResult::err("limit must be an integer between 1 and 100."),
            Err(message) => return ToolResult::err(message),
        };
        let window = match optional_int(obj.get("window"), "window") {
            Ok(None) => DEFAULT_WINDOW as usize,
            Ok(Some(value)) if (1..=MAX_WINDOW).contains(&value) => value as usize,
            Ok(Some(_)) => return ToolResult::err("window must be an integer between 1 and 20."),
            Err(message) => return ToolResult::err(message),
        };
        let summarize = match obj.get("summarize") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => return ToolResult::err("summarize must be a boolean."),
        };
        let Some(port) = ctx.search_port.clone() else {
            return ToolResult::err("session search is not available for this session");
        };
        let request = SearchRequestView {
            query: query.to_string(),
            session_id,
            project,
            kind,
            since,
            until,
            offset,
            limit,
            summarize,
            around_message_id: around.clone(),
            around_window: window,
        };
        let response = match port.search(request) {
            Ok(response) => response,
            Err(message) => return ToolResult::err(format!("session search failed: {message}")),
        };
        let content = render_response(query, around.as_deref(), &response);
        let metadata = json!({
            "browse": response.browse,
            "complete": response.complete,
            "total": response.total,
            "offset": response.offset,
            "limit": response.limit,
            "has_more": response.has_more,
            "live_tail": response.live_tail,
            "reason": response.reason,
            "hits": response.hits.len(),
            "summary": response.summary.is_some(),
        });
        ToolResult::ok(content).with_metadata(metadata)
    }
}

fn canonical_kind(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "user" | "prompt" => Some("user"),
        "assistant" | "reply" => Some("assistant"),
        "tool" | "output" => Some("tool"),
        _ => None,
    }
}

fn optional_string(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn optional_int(value: Option<&Value>, name: &str) -> Result<Option<u64>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("{name} must be a non-negative integer.")),
    }
}

fn nonneg_arg(value: Option<&Value>, min: u64, max: u64, name: &str) -> Result<u64, String> {
    match optional_int(value, name)? {
        None => Ok(min),
        Some(value) if value >= min && value <= max => Ok(value),
        Some(_) => Err(format!("{name} is out of range.")),
    }
}

fn time_arg(value: Option<&Value>) -> Result<Option<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => {
            let trimmed = text.trim();
            Ok((!trimmed.is_empty()).then(|| trimmed.to_string()))
        }
        Some(Value::Number(number)) => Ok(Some(number.to_string())),
        Some(_) => Err("since/until must be an ISO date string or unix timestamp.".into()),
    }
}

fn flat(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for ch in text.chars() {
        if ch.is_whitespace() || ch.is_control() {
            if !space && !out.is_empty() {
                out.push(' ');
                space = true;
            }
        } else {
            out.push(ch);
            space = false;
        }
    }
    out.trim().to_string()
}

fn render_response(query: &str, around: Option<&str>, response: &SearchResponseView) -> String {
    let mut lines = Vec::new();
    if response.browse {
        let target = around.unwrap_or("message");
        lines.push(format!("Messages around {target}:"));
        if response.hits.is_empty() {
            lines.push("(no indexed messages around that point)".to_string());
        }
        for hit in &response.hits {
            lines.push(format!(
                "{} [{}] {} ts={}",
                hit.message_id, hit.role, hit.kind, hit.ts
            ));
            lines.push(format!("  {}", flat(&hit.snippet)));
        }
        return lines.join("\n");
    }
    let status = if response.complete {
        "complete".to_string()
    } else {
        format!(
            "incomplete: {}",
            response.reason.as_deref().unwrap_or("unknown reason")
        )
    };
    let total = response
        .total
        .map(|total| total.to_string())
        .unwrap_or_else(|| "unknown".to_string());
    lines.push(format!(
        "Search results for \"{query}\" (showing {} from offset {}, total {total}, {status}):",
        response.hits.len(),
        response.offset
    ));
    if response.hits.is_empty() {
        lines.push("(no matches)".to_string());
    }
    for hit in &response.hits {
        let title = hit
            .session_title
            .as_deref()
            .filter(|title| !title.is_empty())
            .map(|title| format!(" — {title}"))
            .unwrap_or_default();
        lines.push(format!(
            "- {} [{}] {} ts={}{title}",
            hit.message_id, hit.role, hit.kind, hit.ts
        ));
        lines.push(format!("  {}", flat(&hit.snippet)));
    }
    if response.has_more {
        lines.push("More results are available: increase offset or narrow the query.".to_string());
    }
    if response.live_tail > 0 {
        lines.push(format!(
            "Live tail: {} unindexed message(s) merged.",
            response.live_tail
        ));
    }
    if let Some(summary) = response.summary.as_deref().filter(|s| !s.trim().is_empty()) {
        lines.push(String::new());
        lines.push("Summary:".to_string());
        lines.push(summary.trim().to_string());
    } else if let Some(note) = response
        .summary_note
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        lines.push(format!("Summary unavailable: {}", note.trim()));
    }
    lines.join("\n")
}
