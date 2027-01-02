//! Search result types, query filters and scan limits shared by the kernel
//! search projection, the SDK layer and host tool ports.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::limits::{
    SEARCH_DEFAULT_LIMIT, SEARCH_LARGE_SCAN_DOCS, SEARCH_MAX_LIMIT, SEARCH_MAX_QUERY_CHARS,
    SEARCH_MAX_SCAN_DOCS, SEARCH_TIME_BUDGET_MS,
};
use crate::search_text::bound_chars;

pub use crate::search_text::{SearchKind, parse_time_bound, snippet_from_text as preview_snippet};

/// Reason when the index exceeds the scan budget.
pub const REASON_SCAN_BUDGET: &str = "scan_budget_exceeded";
/// Reason when the scan worker exceeds its wall-clock budget.
pub const REASON_TIME_BUDGET: &str = "time_budget_exceeded";
/// Reason when the large-scan worker fails.
pub const REASON_WORKER_FAILED: &str = "worker_failed";

/// Search request with optional filters. `kind` filters by extracted role
/// (`user`, `assistant`, `tool`); `project` matches the session `work_dir`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SearchQuery {
    pub text: String,
    pub session_id: Option<String>,
    pub agent_id: Option<String>,
    pub project: Option<String>,
    pub kind: Option<SearchKind>,
    pub since_ms: Option<i64>,
    pub until_ms: Option<i64>,
    pub offset: usize,
    pub limit: usize,
}

impl SearchQuery {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            limit: SEARCH_DEFAULT_LIMIT,
            ..Default::default()
        }
    }

    pub fn for_session(mut self, session_id: impl Into<String>) -> Self {
        self.session_id = Some(session_id.into());
        self
    }

    pub fn with_project(mut self, project: impl Into<String>) -> Self {
        self.project = Some(project.into());
        self
    }

    pub fn with_kind(mut self, kind: SearchKind) -> Self {
        self.kind = Some(kind);
        self
    }

    pub fn with_window(mut self, offset: usize, limit: usize) -> Self {
        self.offset = offset;
        self.limit = limit;
        self
    }

    pub fn with_time(mut self, since_ms: Option<i64>, until_ms: Option<i64>) -> Self {
        self.since_ms = since_ms;
        self.until_ms = until_ms;
        self
    }

    pub fn bounded_limit(&self) -> usize {
        let limit = if self.limit == 0 {
            SEARCH_DEFAULT_LIMIT
        } else {
            self.limit
        };
        limit.min(SEARCH_MAX_LIMIT)
    }

    /// Trim strings, bound the query length and clamp the page size.
    pub fn normalized(&self) -> Self {
        let mut out = self.clone();
        out.text = bound_chars(out.text.trim(), SEARCH_MAX_QUERY_CHARS);
        out.session_id = nonempty(out.session_id);
        out.agent_id = nonempty(out.agent_id);
        out.project = nonempty(out.project);
        out.limit = out.bounded_limit();
        out
    }
}

fn nonempty(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

/// One search hit. `message_id` is the stable `<session_id>:<seq>` identifier
/// used for browse-around requests.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct SearchHit {
    pub session_id: String,
    pub agent_id: String,
    pub seq: u64,
    pub message_id: String,
    pub kind: String,
    pub role: SearchKind,
    pub ts: i64,
    pub snippet: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<String>,
}

/// One page of search results with honest completeness metadata.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SearchPage {
    pub hits: Vec<SearchHit>,
    pub total: Option<u64>,
    pub has_more: bool,
    pub complete: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub offset: usize,
    pub limit: usize,
    /// Number of unindexed live-tail documents merged by the SDK layer.
    #[serde(default)]
    pub live_tail: usize,
}

impl SearchPage {
    pub(crate) fn empty(query: &SearchQuery) -> Self {
        Self {
            hits: Vec::new(),
            total: Some(0),
            has_more: false,
            complete: true,
            reason: None,
            offset: query.offset,
            limit: query.limit,
            live_tail: 0,
        }
    }

    pub(crate) fn incomplete(query: &SearchQuery, reason: &str) -> Self {
        Self {
            hits: Vec::new(),
            total: None,
            has_more: false,
            complete: false,
            reason: Some(reason.to_string()),
            offset: query.offset,
            limit: query.limit,
            live_tail: 0,
        }
    }
}

/// Scan limits; the default enables the worker above `SEARCH_LARGE_SCAN_DOCS`
/// documents and reports incomplete above `SEARCH_MAX_SCAN_DOCS`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SearchLimits {
    pub worker_threshold_docs: usize,
    pub max_scan_docs: usize,
    pub time_budget_ms: u64,
}

impl Default for SearchLimits {
    fn default() -> Self {
        Self {
            worker_threshold_docs: SEARCH_LARGE_SCAN_DOCS,
            max_scan_docs: SEARCH_MAX_SCAN_DOCS,
            time_budget_ms: SEARCH_TIME_BUDGET_MS,
        }
    }
}
