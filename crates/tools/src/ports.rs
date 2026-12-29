//! ToolContext host ports (spec 0021d): optional capabilities injected by the
//! SDK/runtime so the tools crate stays a leaf with no dependency cycles.

pub use crate::memory_port::MemoryPort;

fn system_now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Cron job snapshot exposed to `CronCreate`/`CronList`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CronJobView {
    pub id: String,
    pub cron: String,
    pub human_schedule: String,
    pub prompt: String,
    /// Local ISO timestamp with explicit numeric offset (None = no future fire).
    pub next_fire_at: Option<String>,
    pub recurring: bool,
    pub created_at: i64,
    pub stale: bool,
}

/// Input for `CronCreate` (normalized by the host port).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CronCreateRequest {
    pub cron: String,
    pub prompt: String,
    pub recurring: bool,
}

pub trait CronPort: Send + Sync {
    fn create(&self, _request: CronCreateRequest) -> Result<CronJobView, String> {
        Err("cron port unavailable".into())
    }
    fn list(&self) -> Result<Vec<CronJobView>, String> {
        Err("cron port unavailable".into())
    }
    fn delete(&self, _job_id: &str) -> Result<bool, String> {
        Err("cron port unavailable".into())
    }
    fn now_ms(&self) -> i64 {
        system_now_ms()
    }
}

/// Automation create payload passed to `AutomationPort` (trigger/action are
/// strict JSON values deserialized by the host into cron trigger/action types).
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct AutomationCreateView {
    pub name: String,
    pub trigger: serde_json::Value,
    pub action: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub directory: Option<String>,
}

/// Automation snapshot exposed to automation tools.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct AutomationView {
    pub id: String,
    pub name: String,
    pub status: String,
    pub trigger: String,
    pub action: String,
    pub next_due_at: Option<String>,
    pub run_count: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_output: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author_session_id: Option<String>,
}

pub trait AutomationPort: Send + Sync {
    fn create(&self, _request: AutomationCreateView) -> Result<AutomationView, String> {
        Err("automation port unavailable".into())
    }
    fn list(&self) -> Result<Vec<AutomationView>, String> {
        Err("automation port unavailable".into())
    }
    fn pause(&self, _automation_id: &str) -> Result<AutomationView, String> {
        Err("automation port unavailable".into())
    }
    fn resume(&self, _automation_id: &str) -> Result<AutomationView, String> {
        Err("automation port unavailable".into())
    }
    fn delete(&self, _automation_id: &str) -> Result<bool, String> {
        Err("automation port unavailable".into())
    }
    fn now_ms(&self) -> i64 {
        system_now_ms()
    }
}

pub trait HistoryPort: Send + Sync {
    /// Legacy labeled snapshot hook.
    fn snapshot(&self, _label: &str) -> Result<String, String> {
        Err("history port unavailable".into())
    }

    /// Capture a file's pre-image before a mutating tool changes it.
    fn before_write(&self, _path: &str) -> Result<(), String> {
        Ok(())
    }

    /// Restore files from history (`turn` defaults to the latest recorded
    /// turn), returning a model-facing report.
    fn restore(
        &self,
        _turn: Option<u64>,
        _paths: Option<Vec<String>>,
        _force: bool,
    ) -> Result<String, String> {
        Err("history is not available".into())
    }
}

pub trait SearchPort: Send + Sync {
    fn search_sessions(&self, _query: &str, _limit: usize) -> Result<Vec<String>, String> {
        Err("search port unavailable".into())
    }
}

pub trait LspPort: Send + Sync {
    fn diagnostics(&self, _path: &str) -> Result<String, String> {
        Err("lsp port unavailable".into())
    }
}

pub trait MediaPort: Send + Sync {
    fn read_media(&self, _path: &str) -> Result<String, String> {
        Err("media port unavailable".into())
    }
}

pub trait NotifyPort: Send + Sync {
    fn notify(&self, _message: &str) -> Result<(), String> {
        Err("notify port unavailable".into())
    }
}

/// One permission rule requested by `RequestPermissions`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PermissionRuleRequest {
    pub decision: String,
    pub scope: String,
    pub pattern: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// Outcome of a permission request: accepted patterns and refusal lines.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PermissionGrant {
    pub granted: Vec<String>,
    pub refused: Vec<String>,
}

/// Host permission approval hook used by `RequestPermissions`.
pub trait PermissionPort: Send + Sync {
    fn request(&self, _rules: Vec<PermissionRuleRequest>) -> Result<PermissionGrant, String> {
        Err("permission port unavailable".into())
    }
}

/// Web search request handed to a host search provider.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WebSearchRequest {
    pub query: String,
}

/// One web search result.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WebSearchResult {
    pub title: String,
    pub url: String,
    #[serde(default)]
    pub snippet: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<String>,
}

/// Web search response with provider attribution.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct WebSearchResponse {
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub results: Vec<WebSearchResult>,
}

/// Host-injected web search provider (absent host => WebSearch is not listed).
#[async_trait::async_trait]
pub trait WebSearchPort: Send + Sync {
    /// Optional stable provider id used by `websearch.use` policy gates.
    fn provider_id(&self) -> Option<&str> {
        None
    }

    async fn search(&self, _request: WebSearchRequest) -> Result<WebSearchResponse, String> {
        Err("web search unavailable".into())
    }
}

/// URL fetch request handed to a host fetch provider.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FetchUrlRequest {
    pub url: String,
}

/// URL fetch response; `extracted` distinguishes main text from verbatim body.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FetchUrlResponse {
    pub url: String,
    pub status: u16,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_type: Option<String>,
    pub text: String,
    #[serde(default)]
    pub extracted: bool,
    #[serde(default)]
    pub truncated: bool,
}

/// Host-injected URL fetcher (absent host => FetchURL is not listed).
#[async_trait::async_trait]
pub trait FetchUrlPort: Send + Sync {
    async fn fetch(&self, _request: FetchUrlRequest) -> Result<FetchUrlResponse, String> {
        Err("fetch URL unavailable".into())
    }
}

/// One `Agent` tool spawn request handed to the host subagent runner.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SubagentRequest {
    pub prompt: String,
    pub description: String,
    /// `None` means the default `coder` (only allowed for new agents; a
    /// resumed agent keeps its original type).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subagent_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume: Option<String>,
    #[serde(default)]
    pub run_in_background: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Local paths / http(s) URLs attached to the child's first prompt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    /// Per-request timeout override (swarm tasks use `[swarm].timeout_ms`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_ms: Option<u64>,
    /// Parent `AgentSwarm` tool call id (swarm tasks only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_tool_call_id: Option<String>,
    /// 1-based swarm item index (presence marks a swarm task, exempt from the
    /// normal child concurrency cap and 3-5 word description rule).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swarm_index: Option<u32>,
    /// Original item value filled into the template (for swarm result/UI).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub swarm_item: Option<String>,
}

/// Host swarm state/event sink for the `AgentSwarm` tool (durable mode enter
/// plus `swarm_started` / `swarm_item` / `swarm_completed` events).
pub trait SwarmPort: Send + Sync {
    /// Enter swarm mode with the `tool` trigger (no-op when already active).
    fn enter_tool_mode(&self) -> Result<(), String> {
        Ok(())
    }

    /// Append one durable swarm event (`swarm_started`, `swarm_item`,
    /// `swarm_completed`).
    fn record_event(&self, _kind: &str, _payload: serde_json::Value) -> Result<(), String> {
        Ok(())
    }
}

/// Outcome returned to the parent agent for one `Agent` call.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SubagentOutcome {
    pub agent_id: String,
    pub subagent_type: String,
    pub description: String,
    pub provider: String,
    pub model: String,
    /// `completed` (or `stopped`) for a foreground run, `background` when queued.
    pub status: String,
    #[serde(default)]
    pub resumed: bool,
    /// Final handoff text (foreground; empty for a background start).
    #[serde(default)]
    pub result: String,
    /// Effective delegation role: `leaf` or `orchestrator` (depth-derived).
    #[serde(default)]
    pub role: String,
    /// Depth of this child below the top-level agent (1 = direct child).
    #[serde(default)]
    pub depth: u32,
}

/// Snapshot of one known subagent for `action: list` and live control.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SubagentInfo {
    pub agent_id: String,
    pub subagent_type: String,
    pub description: String,
    pub parent_agent: String,
    pub depth: u32,
    pub role: String,
    /// `running` | `completed` | `failed` | `stopped`.
    pub status: String,
    pub provider: String,
    pub model: String,
    pub goal: String,
    #[serde(default)]
    pub result_preview: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default)]
    pub children: Vec<String>,
    #[serde(default)]
    pub tool_count: u64,
    #[serde(default)]
    pub progress: String,
    #[serde(default)]
    pub heartbeat_ms: i64,
    #[serde(default)]
    pub started_ms: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub transcript_path: Option<String>,
}

/// Result of `action: stop` (includes the partial/final handoff text).
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SubagentStopResult {
    pub info: SubagentInfo,
    #[serde(default)]
    pub result: String,
    #[serde(default)]
    pub stopped: bool,
}

/// Host-injected subagent runner (absent host => `Agent` fails closed).
#[async_trait::async_trait]
pub trait SubagentPort: Send + Sync {
    async fn spawn(&self, _request: SubagentRequest) -> Result<SubagentOutcome, String> {
        Err("subagents are not available (no host subagent runner configured).".into())
    }

    async fn list(&self) -> Result<Vec<SubagentInfo>, String> {
        Err("subagents are not available (no host subagent runner configured).".into())
    }

    async fn steer(&self, _agent_id: &str, _message: &str) -> Result<SubagentInfo, String> {
        Err("subagents are not available (no host subagent runner configured).".into())
    }

    async fn stop(&self, _agent_id: &str) -> Result<SubagentStopResult, String> {
        Err("subagents are not available (no host subagent runner configured).".into())
    }
}
