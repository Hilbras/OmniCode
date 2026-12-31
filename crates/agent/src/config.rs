//! `AgentConfig`: loop configuration shared across the agent modules.

use omnicode_providers::Message;
use serde_json::Value;

use crate::steer;
use crate::{CancelToken, GuardConfig, RetryPolicy, ShellPolicy};

pub(crate) fn describe_call(name: &str, args: &Value) -> String {
    match name {
        "Bash" => {
            let command = args.get("command").and_then(|v| v.as_str());
            let cwd = args
                .get("cwd")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|value| !value.is_empty());
            match (command, cwd) {
                (Some(c), Some(cwd)) => format!("run `{c}` in {cwd}"),
                (Some(c), None) => format!("run `{c}`"),
                (None, Some(cwd)) => format!("run a shell command in {cwd}"),
                (None, None) => "run a shell command".into(),
            }
        }
        "Write" | "Edit" | "ApplyPatch" => args
            .get("path")
            .or_else(|| args.get("file_path"))
            .and_then(|v| v.as_str())
            .map(|p| format!("{name} {p}"))
            .unwrap_or_else(|| format!("{name} a file")),
        "ExitPlanMode" => "present the plan for approval".into(),
        _ => format!("run {name}"),
    }
}

/// Loop configuration.
#[derive(Clone)]
pub struct AgentConfig {
    pub max_steps: usize,
    pub cwd: std::path::PathBuf,
    pub permission_mode: String,
    /// Plan mode: read-only exploration; file edits are denied with a clear
    /// message until plan mode is turned off (old `PlanService` write guard).
    pub plan_mode: bool,
    /// Current plan file path (plan mode allows writing only this file).
    pub plan_file: Option<std::path::PathBuf>,
    pub system: Option<String>,
    pub model: String,
    pub provider: String,
    pub effort: Option<String>,
    /// Maximum output tokens for model requests (resolved model metadata).
    pub max_tokens: Option<u32>,
    /// Cooperative cancellation shared with the host UI.
    pub cancel: CancelToken,
    /// Host callback for interactive questions (`AskUserQuestion`).
    pub ask_user: Option<omnicode_tools::question::QuestionHook>,
    pub steer: Option<steer::SteerInbox>,
    /// Path patterns that are denied in every mode (`[permissions].hard_deny`).
    pub hard_deny: Vec<String>,
    /// Home directory for `~` expansion (None → `HOME` env).
    pub home: Option<std::path::PathBuf>,
    pub session_approved: std::collections::BTreeSet<String>,
    /// Current todo list (`ToolContext::facts["todos"]`).
    pub todos: Vec<omnicode_tools::builtins::todo::TodoItem>,
    /// Current goal (`ToolContext::facts["goal"]`).
    pub goal: Option<omnicode_tools::goal::GoalState>,
    pub allowed_tools: Option<Vec<String>>,
    /// Tool names refused with the subagent allowlist message before lookup.
    pub denied_tools: Vec<String>,
    /// Request projection applied to a clone of the history before model calls.
    pub project_request: Option<RequestProjector>,
    /// Shell policy: dangerous-command guard, exec-policy rules, sandbox.
    pub shell_policy: Option<ShellPolicy>,
    /// Config policy statements: `tool.use` denies refuse calls before
    /// permission/approval; allow statements never grant permission.
    pub statement_policy: crate::StatementPolicy,
    /// Per-session AGENTS.md hint cache shared with tools (None → disabled).
    pub hint_cache: Option<std::sync::Arc<omnicode_tools::hints::HintCache>>,
    pub file_cache: std::sync::Arc<omnicode_tools::FileReadCache>,
    pub retry: RetryPolicy,
    pub guards: GuardConfig,
    /// Managed spill directory for truncated tool output (None → head+tail
    /// without spilling).
    pub spill_dir: Option<std::path::PathBuf>,
    /// Live tool update sink (call id, update) forwarded to ToolContext.
    pub on_tool_output: Option<omnicode_tools::ToolUpdateCallback>,
    pub session_dir: Option<std::path::PathBuf>,
    /// Experimental NotifyUser tool enabled flag.
    pub notify_user: bool,
    pub web_search_port: Option<std::sync::Arc<dyn omnicode_tools::WebSearchPort>>,
    pub fetch_url_port: Option<std::sync::Arc<dyn omnicode_tools::FetchUrlPort>>,
    pub context_facts: serde_json::Value,
    /// Additional structured facts exposed to tool contexts (subagent limits etc.).
    pub extra_facts: std::collections::BTreeMap<String, Value>,
    /// Host background task manager injected into tool contexts.
    pub task_port: Option<std::sync::Arc<dyn omnicode_tools::task_port::TaskPort>>,
    /// Host cron port injected into `CronCreate`/`CronList`/`CronDelete`.
    pub cron_port: Option<std::sync::Arc<dyn omnicode_tools::CronPort>>,
    /// Host automation port injected into automation tools.
    pub automation_port: Option<std::sync::Arc<dyn omnicode_tools::AutomationPort>>,
    /// Host memory port injected into memory tools.
    pub memory_port: Option<std::sync::Arc<dyn omnicode_tools::MemoryPort>>,
    /// File-history port: snapshots before mutating writes and backs the
    /// `RestoreFile` tool.
    pub history_port: Option<std::sync::Arc<dyn omnicode_tools::HistoryPort>>,
    /// Host session-search port injected into `SearchSessions`.
    pub search_port: Option<std::sync::Arc<dyn omnicode_tools::SearchPort>>,
    /// Host media-reading port injected into `ReadMediaFile`.
    pub media_port: Option<std::sync::Arc<dyn omnicode_tools::MediaPort>>,
    /// Host language-server port injected into `Lsp`.
    pub lsp_port: Option<std::sync::Arc<dyn omnicode_tools::LspPort>>,
    /// Additional workspace roots (`/add-dir` / `[workspace] additional_dirs`)
    /// allowed by path policy.
    pub additional_dirs: Vec<std::path::PathBuf>,
    /// External hook runner (None when no `[[hooks]]` are configured).
    pub hooks: Option<omnicode_hooks::HookRunner>,
    /// Host subagent runner injected into the `Agent` tool context.
    pub subagent_port: Option<std::sync::Arc<dyn omnicode_tools::SubagentPort>>,
    /// Swarm mode active for this turn (manual/task start, or toggled on by
    /// an in-turn `AgentSwarm` tool entry): auto-approves `AgentSwarm`.
    pub swarm_mode: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// Host swarm state/event sink injected into the `AgentSwarm` tool context.
    pub swarm_port: Option<std::sync::Arc<dyn omnicode_tools::SwarmPort>>,
    /// Per-turn hard budget handed down by the host (spec 0023e).
    pub budget: Option<TurnBudget>,
    /// Server-side credential injections for host-restricted Bash commands
    /// forwarded through the local egress broker (spec 0031c).
    pub egress_credentials: Vec<omnicode_egress::BrokerCredential>,
}

/// One hard-limit dimension enforced inside an agent turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BudgetLimit {
    /// `"session"` or `"agent"`.
    pub scope: String,
    /// Configured ceiling (tokens, or wall-clock milliseconds).
    pub limit_value: u64,
    /// Already consumed before this turn started.
    pub base: u64,
}

/// Per-turn hard budget handed down by the host (spec 0023e).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TurnBudget {
    pub tokens: Option<BudgetLimit>,
    pub wall_clock_ms: Option<BudgetLimit>,
}

/// A host-supplied projection run on the request history before each model
/// call (the durable history is never modified).
pub type RequestProjector = std::sync::Arc<dyn Fn(&mut Vec<Message>) + Send + Sync>;

impl std::fmt::Debug for AgentConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AgentConfig")
            .field("model", &self.model)
            .field("permission_mode", &self.permission_mode)
            .field("plan_mode", &self.plan_mode)
            .field("max_steps", &self.max_steps)
            .finish_non_exhaustive()
    }
}

impl AgentConfig {
    pub fn new(cwd: impl Into<std::path::PathBuf>, model: impl Into<String>) -> Self {
        Self {
            max_steps: 16,
            cwd: cwd.into(),
            permission_mode: "auto".into(),
            plan_mode: false,
            plan_file: None,
            system: None,
            model: model.into(),
            provider: String::new(),
            effort: None,
            max_tokens: None,
            cancel: CancelToken::new(),
            ask_user: None,
            steer: None,
            hard_deny: Vec::new(),
            home: None,
            session_approved: std::collections::BTreeSet::new(),
            todos: Vec::new(),
            goal: None,
            allowed_tools: None,
            denied_tools: Vec::new(),
            project_request: None,
            shell_policy: None,
            statement_policy: crate::StatementPolicy::empty(),
            hint_cache: None,
            file_cache: std::sync::Arc::new(omnicode_tools::FileReadCache::new()),
            retry: RetryPolicy::default(),
            guards: GuardConfig::default(),
            spill_dir: None,
            on_tool_output: None,
            session_dir: None,
            notify_user: false,
            web_search_port: None,
            fetch_url_port: None,
            context_facts: serde_json::Value::Null,
            extra_facts: std::collections::BTreeMap::new(),
            task_port: None,
            cron_port: None,
            automation_port: None,
            memory_port: None,
            history_port: None,
            search_port: None,
            media_port: None,
            lsp_port: None,
            additional_dirs: Vec::new(),
            hooks: None,
            subagent_port: None,
            swarm_mode: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            swarm_port: None,
            budget: None,
            egress_credentials: Vec::new(),
        }
    }
}
