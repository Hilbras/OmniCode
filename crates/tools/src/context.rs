//! Runtime context handed to a tool execution (spec 0021d ports included).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;

use crate::contract::{CallRequest, ToolUpdate, ToolUpdateCallback};
use crate::ports::{
    AutomationPort, CronPort, FetchUrlPort, HistoryPort, LspPort, MediaPort, MemoryPort,
    NotifyPort, PermissionPort, SearchPort, SubagentPort, SwarmPort, WebSearchPort,
};

/// Per-command exec-policy host allowlist resolver (used when the context has
/// no explicit `allowed_hosts`).
pub type AllowedHostsResolver = Arc<dyn Fn(&str) -> Option<Vec<String>> + Send + Sync>;

#[derive(Clone)]
pub struct ToolContext {
    pub session_id: String,
    pub turn_id: u64,
    pub tool_call_id: String,
    pub cwd: PathBuf,
    /// Cancellation signal (tokio).
    pub cancel: Arc<tokio::sync::Notify>,
    /// Streaming update callback (optional).
    pub on_update: Option<ToolUpdateCallback>,
    /// Arbitrary structured facts tools may read (mode, grants, etc.).
    pub facts: BTreeMap<String, Value>,
    /// Host callback for interactive user questions (None → unsupported).
    pub ask_user: Option<crate::question::QuestionHook>,
    /// Workspace/sensitive/hard-deny path policy (None → permissive legacy path).
    pub path_policy: Option<Arc<crate::path_policy::PathPolicy>>,
    /// Resolved sandbox settings for shell commands (None → direct execution).
    pub sandbox: Option<Arc<omnicode_sandbox::SandboxSettings>>,
    /// Exec-policy allowlist for one command (Bash enforces via local broker
    /// or refuses when no proxy path exists).
    pub allowed_hosts: Option<Vec<String>>,
    /// Per-command host allowlist resolver from the shell policy.
    pub allowed_hosts_resolver: Option<AllowedHostsResolver>,
    /// Server-side credential injections for broker-forwarded requests.
    pub egress_credentials: Vec<omnicode_egress::BrokerCredential>,
    pub hint_cache: Option<Arc<crate::hints::HintCache>>,
    pub file_cache: Arc<crate::file_cache::FileReadCache>,
    /// Managed spill directory for tools that spill their own output.
    pub spill_dir: Option<PathBuf>,
    /// Background task manager seam (None -> inline default manager).
    pub task_port: Option<Arc<dyn crate::task_port::TaskPort>>,
    pub memory_port: Option<Arc<dyn MemoryPort>>,
    pub cron_port: Option<Arc<dyn CronPort>>,
    pub automation_port: Option<Arc<dyn AutomationPort>>,
    pub history_port: Option<Arc<dyn HistoryPort>>,
    pub search_port: Option<Arc<dyn SearchPort>>,
    pub lsp_port: Option<Arc<dyn LspPort>>,
    pub media_port: Option<Arc<dyn MediaPort>>,
    pub notify_port: Option<Arc<dyn NotifyPort>>,
    pub permission_port: Option<Arc<dyn PermissionPort>>,
    pub web_search_port: Option<Arc<dyn WebSearchPort>>,
    pub fetch_url_port: Option<Arc<dyn FetchUrlPort>>,
    pub subagent_port: Option<Arc<dyn SubagentPort>>,
    /// Host swarm state/event sink for `AgentSwarm`.
    pub swarm_port: Option<Arc<dyn SwarmPort>>,
    /// Fires when a steer message is queued (WaitFor ends early).
    pub steer_signal: Option<Arc<tokio::sync::Notify>>,
}

impl ToolContext {
    pub fn new(cwd: impl Into<PathBuf>) -> Self {
        Self {
            session_id: String::new(),
            turn_id: 0,
            tool_call_id: String::new(),
            cwd: cwd.into(),
            cancel: Arc::new(tokio::sync::Notify::new()),
            on_update: None,
            facts: BTreeMap::new(),
            ask_user: None,
            path_policy: None,
            sandbox: None,
            allowed_hosts: None,
            allowed_hosts_resolver: None,
            egress_credentials: Vec::new(),
            hint_cache: None,
            file_cache: Arc::new(crate::file_cache::FileReadCache::new()),
            spill_dir: None,
            task_port: None,
            memory_port: None,
            cron_port: None,
            automation_port: None,
            history_port: None,
            search_port: None,
            lsp_port: None,
            media_port: None,
            notify_port: None,
            permission_port: None,
            web_search_port: None,
            fetch_url_port: None,
            subagent_port: None,
            swarm_port: None,
            steer_signal: None,
        }
    }

    pub fn with_task_port(mut self, port: Arc<dyn crate::task_port::TaskPort>) -> Self {
        self.task_port = Some(port);
        self
    }

    pub fn with_memory_port(mut self, port: Arc<dyn MemoryPort>) -> Self {
        self.memory_port = Some(port);
        self
    }

    pub fn with_cron_port(mut self, port: Arc<dyn CronPort>) -> Self {
        self.cron_port = Some(port);
        self
    }

    pub fn with_automation_port(mut self, port: Arc<dyn AutomationPort>) -> Self {
        self.automation_port = Some(port);
        self
    }

    pub fn with_history_port(mut self, port: Arc<dyn HistoryPort>) -> Self {
        self.history_port = Some(port);
        self
    }

    pub fn with_search_port(mut self, port: Arc<dyn SearchPort>) -> Self {
        self.search_port = Some(port);
        self
    }

    pub fn with_lsp_port(mut self, port: Arc<dyn LspPort>) -> Self {
        self.lsp_port = Some(port);
        self
    }

    pub fn with_media_port(mut self, port: Arc<dyn MediaPort>) -> Self {
        self.media_port = Some(port);
        self
    }

    pub fn with_notify_port(mut self, port: Arc<dyn NotifyPort>) -> Self {
        self.notify_port = Some(port);
        self
    }

    pub fn with_permission_port(mut self, port: Arc<dyn PermissionPort>) -> Self {
        self.permission_port = Some(port);
        self
    }

    pub fn with_web_search_port(mut self, port: Arc<dyn WebSearchPort>) -> Self {
        self.web_search_port = Some(port);
        self
    }

    pub fn with_fetch_url_port(mut self, port: Arc<dyn FetchUrlPort>) -> Self {
        self.fetch_url_port = Some(port);
        self
    }

    pub fn with_subagent_port(mut self, port: Arc<dyn SubagentPort>) -> Self {
        self.subagent_port = Some(port);
        self
    }

    pub fn with_swarm_port(mut self, port: Arc<dyn SwarmPort>) -> Self {
        self.swarm_port = Some(port);
        self
    }

    pub fn with_steer_signal(mut self, signal: Arc<tokio::sync::Notify>) -> Self {
        self.steer_signal = Some(signal);
        self
    }

    pub fn with_spill_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.spill_dir = Some(dir.into());
        self
    }

    pub fn with_file_cache(mut self, cache: Arc<crate::file_cache::FileReadCache>) -> Self {
        self.file_cache = cache;
        self
    }

    pub fn with_path_policy(mut self, policy: Arc<crate::path_policy::PathPolicy>) -> Self {
        self.path_policy = Some(policy);
        self
    }

    pub fn with_sandbox(mut self, settings: Arc<omnicode_sandbox::SandboxSettings>) -> Self {
        self.sandbox = Some(settings);
        self
    }

    pub fn with_allowed_hosts(mut self, hosts: Option<Vec<String>>) -> Self {
        self.allowed_hosts = hosts;
        self
    }

    pub fn with_allowed_hosts_resolver(mut self, resolver: AllowedHostsResolver) -> Self {
        self.allowed_hosts_resolver = Some(resolver);
        self
    }

    pub fn with_egress_credential(mut self, credential: omnicode_egress::BrokerCredential) -> Self {
        self.egress_credentials.push(credential);
        self
    }

    /// Resolve a raw path against the policy (or cwd + `~` expansion).
    pub fn resolve_path(&self, path: &str) -> PathBuf {
        match &self.path_policy {
            Some(policy) => policy.resolve(path),
            None => {
                let home = std::env::var_os("HOME")
                    .map(PathBuf::from)
                    .unwrap_or_else(|| PathBuf::from("/"));
                let expanded = crate::path_policy::expand_home(path, &home);
                if expanded.is_absolute() {
                    crate::path_policy::normalize_lexical(&expanded)
                } else {
                    crate::path_policy::normalize_lexical(&self.cwd.join(expanded))
                }
            }
        }
    }

    /// Resolve and reject hard-denied paths (fail-closed execution guard).
    pub fn guard_path(&self, path: &str) -> Result<PathBuf, String> {
        if let Some(policy) = &self.path_policy {
            let verdict = policy.check(path);
            if verdict == crate::path_policy::PathVerdict::HardDenied {
                return Err(format!("path '{path}' is blocked by hard-deny policy"));
            }
            return Ok(policy.resolve(path));
        }
        Ok(self.resolve_path(path))
    }

    /// Whether a walk entry should be skipped (hard-denied or sensitive).
    pub fn search_path_blocked(&self, path: &std::path::Path) -> bool {
        let Some(policy) = &self.path_policy else {
            return false;
        };
        policy.is_hard_denied(path) || policy.is_sensitive(path)
    }

    /// Capture a file's pre-image through the host history port (no-op when
    /// no history port is attached).
    pub fn record_history_before(&self, path: &std::path::Path) -> Result<(), String> {
        if let Some(port) = &self.history_port {
            port.before_write(&path.to_string_lossy())
                .map_err(|error| format!("history snapshot failed: {error}"))?;
        }
        Ok(())
    }

    pub fn with_call(mut self, call: &CallRequest) -> Self {
        self.tool_call_id = call.call_id.clone();
        self
    }

    pub fn emit(&self, update: ToolUpdate) {
        if let Some(cb) = &self.on_update {
            cb(&self.tool_call_id, update);
        }
    }
}
