//! Subagent runner: spawn isolated child agents, persist their own wire log,
//! enforce profile allowlists, depth/roles, resume, timeout/cancel, live
//! control and lifecycle events (specs 0019b/c).

#[path = "runner_exec.rs"]
mod runner_exec;
#[path = "runner_hooks.rs"]
mod runner_hooks;
#[path = "runner_prepare.rs"]
mod runner_prepare;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use omnicode_agent::{CancelToken, ShellPolicy, SteerInbox};
use omnicode_prompt::Vars;
use omnicode_session::SessionStore;
use omnicode_tools::builtins::todo::TodoItem;
use omnicode_tools::registry::Registry;
use omnicode_tools::{
    FetchUrlPort, FileReadCache, LspPort, MediaPort, SearchPort, SubagentInfo, SubagentOutcome,
    SubagentPort, SubagentRequest, SubagentStopResult, WebSearchPort,
};

use crate::depth::{
    AgentRole, ChildCredential, CredentialPool, DEFAULT_MAX_CONCURRENT_CHILDREN,
    DEFAULT_MAX_SPAWN_DEPTH,
};
use crate::discovery::AgentDiscovery;
use crate::events;
use crate::model::ChildModel;
use crate::pool::{ModelBinding, ModelPool};
use crate::profile::{AgentProfile, ToolFilter};
use crate::registry::{AgentRegistry, AgentStatus};

pub const DEFAULT_SUBAGENT_MAX_STEPS: usize = 16;
pub const DEFAULT_SUBAGENT_TYPE: &str = "coder";

pub type BackgroundDelivery = Arc<dyn Fn(String) + Send + Sync>;

/// Runtime settings shared by every spawn of one runner.
#[derive(Clone)]
pub struct SubagentSettings {
    pub session_id: String,
    pub parent_agent: String,
    pub cwd: PathBuf,
    pub home: Option<PathBuf>,
    pub permission_mode: String,
    pub hard_deny: Vec<String>,
    pub shell_policy: Option<ShellPolicy>,
    pub statement_policy: omnicode_agent::StatementPolicy,
    pub session_approved: BTreeSet<String>,
    pub timeout_ms: Option<u64>,
    pub max_steps: usize,
    pub base_prompt: String,
    pub vars: Vars,
    pub profiles: Arc<AgentDiscovery>,
    pub model_pool: ModelPool,
    pub primary_model: ModelBinding,
    pub model: Arc<dyn ChildModel>,
    pub base_registry: Registry,
    pub store: Arc<Mutex<SessionStore>>,
    pub background_delivery: Option<BackgroundDelivery>,
    /// Optional live sink for parent-agent lifecycle events (SDK host wires
    /// this to `SessionHandle` subscribers so TUI panels/cards update live).
    pub parent_event_sink: Option<crate::events::ParentEventSink>,
    pub parent_cancel: CancelToken,
    pub file_cache: Arc<FileReadCache>,
    pub spill_dir: Option<PathBuf>,
    pub session_dir: Option<PathBuf>,
    pub hint_cache: Option<Arc<omnicode_tools::hints::HintCache>>,
    pub notify_user: bool,
    pub web_search_port: Option<Arc<dyn WebSearchPort>>,
    pub search_port: Option<Arc<dyn SearchPort>>,
    pub media_port: Option<Arc<dyn MediaPort>>,
    pub lsp_port: Option<Arc<dyn LspPort>>,
    pub fetch_url_port: Option<Arc<dyn FetchUrlPort>>,
    pub todos: Vec<TodoItem>,
    /// Shared session registry (preloaded from durable events when empty).
    pub registry: Arc<AgentRegistry>,
    /// Depth of the calling agent (top-level main = 0).
    pub depth: u32,
    pub max_concurrent_children: usize,
    pub max_spawn_depth: u32,
    pub orchestrator_enabled: bool,
    pub auto_resume: bool,
    /// Parent profile subagent allowlist (`None` = all discovered types).
    pub allowed_subagent_types: Option<ToolFilter>,
    pub credential_pool: Option<Arc<dyn CredentialPool>>,
    /// External hook runner inherited by child turns (None = no hooks).
    pub hooks: Option<omnicode_hooks::HookRunner>,
    /// Per-turn hard budget inherited from `[budgets]` (spec 0023e).
    pub turn_budget: Option<omnicode_agent::TurnBudget>,
    /// Parent plan-mode guard inherited by child turns (read-only planning).
    pub plan_mode: bool,
    pub plan_file: Option<PathBuf>,
}

impl SubagentSettings {
    pub fn new(
        session_id: impl Into<String>,
        profiles: Arc<AgentDiscovery>,
        primary_model: ModelBinding,
        model: Arc<dyn ChildModel>,
        store: Arc<Mutex<SessionStore>>,
    ) -> Self {
        Self {
            session_id: session_id.into(),
            parent_agent: omnicode_session::MAIN_AGENT.to_string(),
            cwd: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
            home: std::env::var_os("HOME").map(PathBuf::from),
            permission_mode: "auto".into(),
            hard_deny: Vec::new(),
            shell_policy: None,
            statement_policy: omnicode_agent::StatementPolicy::empty(),
            session_approved: BTreeSet::new(),
            timeout_ms: None,
            max_steps: DEFAULT_SUBAGENT_MAX_STEPS,
            base_prompt: String::new(),
            vars: Vars::new(),
            profiles,
            model_pool: ModelPool::default(),
            primary_model,
            model,
            base_registry: omnicode_tools::builtins::registry(),
            store,
            background_delivery: None,
            parent_event_sink: None,
            parent_cancel: CancelToken::new(),
            file_cache: Arc::new(FileReadCache::new()),
            spill_dir: None,
            session_dir: None,
            hint_cache: None,
            notify_user: false,
            web_search_port: None,
            search_port: None,
            media_port: None,
            lsp_port: None,
            fetch_url_port: None,
            todos: Vec::new(),
            registry: Arc::new(AgentRegistry::new()),
            depth: 0,
            max_concurrent_children: DEFAULT_MAX_CONCURRENT_CHILDREN,
            max_spawn_depth: DEFAULT_MAX_SPAWN_DEPTH,
            orchestrator_enabled: true,
            auto_resume: false,
            allowed_subagent_types: None,
            credential_pool: None,
            hooks: None,
            turn_budget: None,
            plan_mode: false,
            plan_file: None,
        }
    }

    pub fn with_cwd(mut self, cwd: impl Into<PathBuf>) -> Self {
        self.cwd = cwd.into();
        self
    }

    pub fn with_timeout_ms(mut self, timeout_ms: Option<u64>) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    pub fn with_base_prompt(mut self, base_prompt: impl Into<String>) -> Self {
        self.base_prompt = base_prompt.into();
        self
    }

    pub fn with_model_pool(mut self, pool: ModelPool) -> Self {
        self.model_pool = pool;
        self
    }

    pub fn with_registry(mut self, registry: Registry) -> Self {
        self.base_registry = registry;
        self
    }

    pub fn with_background_delivery(mut self, delivery: BackgroundDelivery) -> Self {
        self.background_delivery = Some(delivery);
        self
    }

    pub fn with_parent_event_sink(mut self, sink: crate::events::ParentEventSink) -> Self {
        self.parent_event_sink = Some(sink);
        self
    }

    pub fn with_parent_cancel(mut self, cancel: CancelToken) -> Self {
        self.parent_cancel = cancel;
        self
    }

    pub fn with_session_approved(mut self, approved: BTreeSet<String>) -> Self {
        self.session_approved = approved;
        self
    }

    pub fn with_limits(mut self, max_concurrent: usize, max_spawn_depth: u32) -> Self {
        self.max_concurrent_children = max_concurrent.max(1);
        self.max_spawn_depth = max_spawn_depth.max(1);
        self
    }
}

pub(crate) struct Prepared {
    pub(crate) agent_id: String,
    pub(crate) profile: AgentProfile,
    pub(crate) binding: ModelBinding,
    pub(crate) prompt: String,
    pub(crate) description: String,
    pub(crate) resumed: bool,
    pub(crate) prior_history: Vec<omnicode_providers::Message>,
    pub(crate) depth: u32,
    pub(crate) role: AgentRole,
    pub(crate) cancel: CancelToken,
    pub(crate) steer: SteerInbox,
    pub(crate) credential: Option<ChildCredential>,
    pub(crate) timeout_ms: Option<u64>,
}

pub(crate) struct Inner {
    pub(crate) settings: SubagentSettings,
    pub(crate) next_id: Mutex<Option<u64>>,
}

/// Host subagent runner implementing the tools `SubagentPort`.
#[derive(Clone)]
pub struct SubagentRunner {
    pub(crate) inner: Arc<Inner>,
}

impl SubagentRunner {
    pub fn new(settings: SubagentSettings) -> Self {
        settings.registry.ensure_loaded(
            &settings.store,
            &settings.session_id,
            &settings.parent_agent,
        );
        Self {
            inner: Arc::new(Inner {
                settings,
                next_id: Mutex::new(None),
            }),
        }
    }

    pub(crate) fn settings(&self) -> &SubagentSettings {
        &self.inner.settings
    }

    pub async fn spawn(&self, request: SubagentRequest) -> Result<SubagentOutcome, String> {
        let prepared = self.prepare(&request)?;
        if request.run_in_background {
            let runner = self.clone();
            let agent_id = prepared.agent_id.clone();
            let subagent_type = prepared.profile.name.clone();
            let description = prepared.description.clone();
            let resumed = prepared.resumed;
            let binding = prepared.binding.clone();
            let role = prepared.role;
            let depth = prepared.depth;
            let thread_agent_id = agent_id.clone();
            let thread_type = subagent_type.clone();
            let thread_description = description.clone();
            std::thread::spawn(move || {
                match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => {
                        let _ = rt.block_on(runner.execute_prepared(prepared, true));
                    }
                    Err(err) => {
                        let _ = runner.fail(
                            &thread_agent_id,
                            &thread_type,
                            &thread_description,
                            &err.to_string(),
                        );
                    }
                }
            });
            return Ok(SubagentOutcome {
                agent_id,
                subagent_type,
                description,
                provider: binding.provider,
                model: binding.model,
                status: "background".into(),
                resumed,
                result: String::new(),
                role: role.as_str().into(),
                depth,
            });
        }
        let mut prepared = prepared;
        let auto_resume = self.settings().auto_resume;
        let mut resumed_attempts = 0u32;
        loop {
            let agent_id = prepared.agent_id.clone();
            match self.execute_prepared(prepared, false).await {
                Ok(outcome) => return Ok(outcome),
                Err(_err)
                    if auto_resume
                        && resumed_attempts < 2
                        && !self.settings().registry.stop_requested(&agent_id)
                        && self.settings().registry.status(&agent_id)
                            == Some(AgentStatus::Failed) =>
                {
                    resumed_attempts += 1;
                    let resume_request = SubagentRequest {
                        prompt: "Continue the task after the previous failure.".into(),
                        description: request.description.clone(),
                        subagent_type: None,
                        resume: Some(agent_id),
                        run_in_background: false,
                        model: None,
                        images: Vec::new(),
                        timeout_ms: request.timeout_ms,
                        parent_tool_call_id: request.parent_tool_call_id.clone(),
                        swarm_index: request.swarm_index,
                        swarm_item: request.swarm_item.clone(),
                    };
                    prepared = self.prepare(&resume_request)?;
                }
                Err(err) => return Err(err),
            }
        }
    }

    pub(crate) fn allocate_agent_id(&self) -> Result<String, String> {
        let mut slot = self
            .inner
            .next_id
            .lock()
            .map_err(|e| format!("agent id lock poisoned: {e}"))?;
        if slot.is_none() {
            let settings = self.settings();
            let store = settings
                .store
                .lock()
                .map_err(|e| format!("session store lock poisoned: {e}"))?;
            let records = store
                .records(&settings.session_id, &settings.parent_agent)
                .map_err(|e| e.to_string())?;
            let from_events = records
                .iter()
                .filter(|r| r.kind == events::AGENT_SPAWNED)
                .filter_map(|r| r.payload.get("agent_id").and_then(|v| v.as_str()))
                .filter_map(|id| id.strip_prefix("agent-"))
                .filter_map(|n| n.parse::<u64>().ok())
                .max()
                .unwrap_or(0);
            let from_registry = settings
                .registry
                .list()
                .iter()
                .filter_map(|info| info.agent_id.strip_prefix("agent-"))
                .filter_map(|n| n.parse::<u64>().ok())
                .max()
                .unwrap_or(0);
            *slot = Some(from_events.max(from_registry) + 1);
        }
        let next = slot.as_mut().expect("initialized above");
        let id = format!("agent-{next}");
        *next += 1;
        Ok(id)
    }
}

#[async_trait::async_trait]
impl SubagentPort for SubagentRunner {
    async fn spawn(&self, request: SubagentRequest) -> Result<SubagentOutcome, String> {
        SubagentRunner::spawn(self, request).await
    }

    async fn list(&self) -> Result<Vec<SubagentInfo>, String> {
        Ok(self.settings().registry.list())
    }

    async fn steer(&self, agent_id: &str, message: &str) -> Result<SubagentInfo, String> {
        self.settings().registry.steer(agent_id, message)
    }

    async fn stop(&self, agent_id: &str) -> Result<SubagentStopResult, String> {
        self.settings().registry.stop(agent_id)
    }
}
