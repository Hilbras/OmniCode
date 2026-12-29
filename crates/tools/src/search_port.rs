//! Session-search host port and view types (spec 0023b). Kept in its own
//! module so `ports.rs` stays small; re-exported from `ports` and the crate.

/// Search request handed to the host session-search implementation.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchRequestView {
    #[serde(default)]
    pub query: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<String>,
    #[serde(default)]
    pub offset: usize,
    #[serde(default)]
    pub limit: usize,
    #[serde(default)]
    pub summarize: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub around_message_id: Option<String>,
    #[serde(default)]
    pub around_window: usize,
}

/// One session-search result exposed to tools.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchHitView {
    pub session_id: String,
    pub agent_id: String,
    pub seq: u64,
    pub message_id: String,
    pub kind: String,
    pub role: String,
    pub ts: i64,
    pub snippet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub work_dir: Option<String>,
}

/// Session-search response with completeness, pagination and summary metadata.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SearchResponseView {
    pub hits: Vec<SearchHitView>,
    pub total: Option<u64>,
    pub has_more: bool,
    pub complete: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    pub offset: usize,
    pub limit: usize,
    #[serde(default)]
    pub live_tail: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary_note: Option<String>,
    #[serde(default)]
    pub browse: bool,
}

pub trait SearchPort: Send + Sync {
    /// Legacy simple search helper (kept for existing host ports).
    fn search_sessions(&self, _query: &str, _limit: usize) -> Result<Vec<String>, String> {
        Err("search port unavailable".into())
    }

    /// Rich session search; hosts that only implement the legacy method keep
    /// the unavailable error.
    fn search(&self, _request: SearchRequestView) -> Result<SearchResponseView, String> {
        Err("search port unavailable".into())
    }
}
