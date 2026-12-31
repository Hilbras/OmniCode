//! SDK wiring for subagents (spec 0019b): discovery, secondary-model pool,
//! production child model (provider hooks + inherited approvals) and the
//! durable synthetic background-result delivery.

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::Arc;

use omnicode_agent::{AgentEvent, ApprovalOutcome, ApprovalPrompt};
use omnicode_config::Config;
use omnicode_prompt::Vars;
use omnicode_providers::{ModelRequest, Provider, StreamEvent};
use omnicode_subagent::{
    ChildModel, ChildModelContext, DiscoveryOptions, ModelBinding, ModelPool, SubagentRunner,
    SubagentSettings, discover,
};
use omnicode_tools::registry::Registry;
use serde_json::json;

use crate::approvals::{ApprovalDecision, ApprovalHandler, ApprovalRequest, ApprovalResponse};
use crate::errors::{SdkError, SdkResult};
use crate::runtime_config::ResolvedRuntime;
use crate::session::SessionHandle;

/// Production child model backend: resolves the bound provider/model per run
/// and streams through the same egress-configured `Provider` as the parent.
pub(crate) struct ProviderChildModel {
    config: Config,
    home: std::path::PathBuf,
    approval: ApprovalHandler,
    handle: SessionHandle,
}

impl ChildModel for ProviderChildModel {
    fn call(
        &self,
        ctx: &ChildModelContext,
        mut request: ModelRequest,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>> {
        let config = self.config.clone();
        let home = self.home.clone();
        let binding = ctx.binding.clone();
        let cancel = ctx.cancel.clone();
        let handle = self.handle.clone();
        let child_id = ctx.agent_id.clone();
        Box::pin(async move {
            let alias = format!("{}/{}", binding.provider, binding.model);
            let runtime = crate::runtime_config::resolve_runtime(&config, &home, &alias)
                .map_err(|e| e.message)?;
            let model_info = runtime.model_info.clone();
            let provider = Provider::new(runtime.provider, runtime.policy)
                .map_err(|e| e.to_string())?
                .with_model_info(model_info.clone())
                .scoped(format!("child:{child_id}"));
            request.effort = binding
                .effort
                .clone()
                .or_else(|| (!runtime.effort.trim().is_empty()).then(|| runtime.effort.clone()));
            if request.max_tokens.is_none() {
                request.max_tokens = model_info
                    .max_output
                    .map(|tokens| tokens.min(u64::from(u32::MAX)) as u32);
            }
            let mut collected: Vec<StreamEvent> = Vec::new();
            tokio::select! {
                biased;
                _ = cancel.cancelled() => Err("cancelled".to_string()),
                result = provider.stream_with(&request, |event| {
                    match &event {
                        StreamEvent::TextDelta { text } => handle.emit_ephemeral(
                            "child_event",
                            json!({
                                "agent_id": &child_id,
                                "kind": "assistant_delta",
                                "payload": { "text": text },
                            }),
                        ),
                        StreamEvent::ThinkingDelta { text } => handle.emit_ephemeral(
                            "child_event",
                            json!({
                                "agent_id": &child_id,
                                "kind": "assistant_delta",
                                "payload": { "thinking": text },
                            }),
                        ),
                        _ => {}
                    }
                    collected.push(event);
                }) => {
                    match result {
                        Ok(_) => Ok(collected),
                        Err(err) => Err(err.into_model_call_failure(collected).encode()),
                    }
                }
            }
        })
    }

    fn approve(
        &self,
        _ctx: &ChildModelContext,
        prompt: ApprovalPrompt,
    ) -> Pin<Box<dyn Future<Output = ApprovalOutcome> + Send + '_>> {
        let handler = self.approval.clone();
        Box::pin(async move {
            let req = ApprovalRequest {
                tool_call_id: prompt.tool_call_id,
                tool_name: prompt.tool_name,
                action: prompt.action,
                args: prompt.args,
                session_id: None,
                turn_id: None,
            };
            let response = tokio::task::spawn_blocking(move || handler(req))
                .await
                .unwrap_or_else(|_| ApprovalResponse::deny("approval handler failed"));
            match response.decision {
                ApprovalDecision::Allow => ApprovalOutcome::Allow,
                ApprovalDecision::AllowSession => ApprovalOutcome::AllowSession,
                ApprovalDecision::Deny => ApprovalOutcome::Deny,
            }
        })
    }

    fn streams_deltas_live(&self) -> bool {
        true
    }

    fn model_info(&self, provider: &str, model: &str) -> Option<omnicode_providers::ModelInfo> {
        let config = omnicode_config::read_file(&self.home.join("config.toml"))
            .ok()
            .flatten()
            .unwrap_or_default();
        let effective = omnicode_config::apply_env_model(&config).ok()?;
        Some(crate::model_metadata::resolve_for(
            &effective, &self.home, provider, model,
        ))
    }

    fn on_event(&self, agent_id: &str, event: &AgentEvent) {
        // Forward child streaming/step/tool events as ephemeral parent events
        // so a live TUI swarm panel can show per-member activity without
        // writing child transcripts into the durable parent wire log.
        if matches!(
            event.kind.as_str(),
            "assistant_delta" | "turn_step" | "tool_call" | "tool_result" | "notify_user"
        ) {
            self.handle.emit_ephemeral(
                "child_event",
                json!({
                    "agent_id": agent_id,
                    "kind": event.kind,
                    "payload": event.payload,
                }),
            );
        }
    }
}

/// Build the per-turn subagent runner from resolved config, discovery,
/// parent agent settings and interactions.
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_subagent_runner(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    registry: &Registry,
    runtime: &ResolvedRuntime,
    base_prompt: &str,
    approval: ApprovalHandler,
    shell_policy: Option<omnicode_agent::ShellPolicy>,
    parent_cancel: omnicode_agent::CancelToken,
    plan_mode: bool,
    plan_file: Option<&Path>,
) -> SdkResult<SubagentRunner> {
    let mut options = DiscoveryOptions::new(cwd, handle.home());
    options.extra_dirs = config.agents.resolved_dirs(handle.home());
    options.plugin_dirs = crate::plugins_runtime::agent_dirs(handle.home(), config);
    let discovery = discover(&options).map_err(SdkError::config)?;
    let profiles = Arc::new(discovery);
    let primary_model = ModelBinding::new(
        runtime.provider.id.clone(),
        runtime.model.clone(),
        Some(runtime.effort.clone()).filter(|s| !s.is_empty()),
    );
    let model_pool = ModelPool::from_config(&config.secondary_model);
    let model: Arc<dyn ChildModel> = Arc::new(ProviderChildModel {
        config: config.clone(),
        home: handle.home().to_path_buf(),
        approval,
        handle: handle.clone(),
    });
    let identity = config.identity.resolve();
    let mut vars = Vars::new();
    vars.insert("product_name".to_string(), identity.name);
    vars.insert("product_slug".to_string(), identity.slug);
    vars.insert("model".to_string(), runtime.model.clone());
    vars.insert("cwd".to_string(), cwd.display().to_string());

    let delivery_handle = handle.clone();
    let background_delivery: omnicode_subagent::runner::BackgroundDelivery =
        Arc::new(move |text: String| {
            // Background handoff arrives as a synthetic user message. The
            // `synthetic` flag keeps session title/last_prompt metadata intact.
            let _ = delivery_handle.append_event(
                "prompt_submitted",
                json!({ "text": text, "synthetic": true, "source": "subagent" }),
            );
        });
    let notify_user = std::env::var("OMNICODE_NOTIFY_USER").ok().is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "on" | "yes"
        )
    });
    let settings = SubagentSettings::new(
        handle.id(),
        profiles,
        primary_model,
        model,
        handle.store.clone(),
    );
    let mut settings = settings
        .with_cwd(cwd)
        .with_timeout_ms(
            config
                .subagent
                .resolve_timeout_ms(handle.options.print_mode),
        )
        .with_base_prompt(base_prompt)
        .with_model_pool(model_pool)
        .with_registry(registry.clone())
        .with_background_delivery(background_delivery)
        .with_parent_cancel(parent_cancel)
        .with_session_approved(handle.session_approved_fingerprints());
    // Route parent-agent lifecycle events (agent_spawned/completed/failed)
    // into the SDK live subscriber stream for the top-level panel/cards. Child
    // wire events stay out of the parent transcript.
    let live_handle = handle.clone();
    let hook_handle = handle.clone();
    let hook_config = config.clone();
    let hook_cwd = cwd.to_path_buf();
    settings.parent_event_sink = Some(Arc::new(move |record| {
        if record.agent_id == omnicode_session::MAIN_AGENT {
            live_handle.emit_record(record);
            crate::hooks_runtime_turn::subagent_event_from_record(
                &hook_handle,
                &hook_config,
                &hook_cwd,
                record,
            );
        }
    }));
    settings.permission_mode = runtime.permission_mode.clone();
    settings.plan_mode = plan_mode;
    settings.plan_file = plan_file.map(Path::to_path_buf);
    settings.hard_deny = config.permissions.hard_deny.clone();
    settings.shell_policy = shell_policy;
    settings.statement_policy = crate::policy_gate::policy(config);
    settings.max_steps = config.loop_control.resolve().max_steps;
    settings.vars = vars;
    settings.file_cache = handle.file_cache.clone();
    settings.spill_dir = Some(omnicode_tools::spill::default_root(handle.home()));
    settings.session_dir = Some(handle.home().join("sessions").join(handle.id()));
    settings.hint_cache = Some(handle.hint_cache.clone());
    settings.notify_user = notify_user;
    settings.web_search_port =
        crate::policy_gate::web_search_port(config, handle.options.web_search.clone());
    settings.search_port = Some(crate::search::search_port(handle));
    settings.media_port = Some(crate::media_runtime::media_port(handle));
    settings.lsp_port = Some(handle.lsp_port());
    settings.fetch_url_port = handle.options.fetch_url.clone();
    settings.registry = Arc::new(omnicode_subagent::AgentRegistry::new());
    settings.max_concurrent_children = config.subagent.resolve_max_concurrent_children();
    settings.max_spawn_depth = config.subagent.resolve_max_spawn_depth();
    settings.orchestrator_enabled = config.subagent.resolve_orchestrator_enabled();
    settings.auto_resume = config.subagent.resolve_auto_resume();
    settings.turn_budget = crate::usage::turn_budget(
        &config.budgets.resolve(),
        &handle.events().unwrap_or_default(),
        omnicode_kernel::now_ms(),
    );
    settings.hooks = crate::hooks_runtime::runner_for(handle, config, cwd);
    Ok(SubagentRunner::new(settings))
}

/// Resolve a session's bound main-agent profile (`--agent`/`--agent-file`).
pub(crate) fn resolve_main_profile(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
) -> SdkResult<Option<omnicode_subagent::AgentProfile>> {
    let Some(bound) = handle.main_agent_profile() else {
        return Ok(None);
    };
    let mut options = DiscoveryOptions::new(cwd, handle.home());
    options.extra_dirs = config.agents.resolved_dirs(handle.home());
    options.plugin_dirs = crate::plugins_runtime::agent_dirs(handle.home(), config);
    if let Some(file) = bound.file {
        options.explicit_files = vec![file];
    }
    let discovery = discover(&options).map_err(SdkError::config)?;
    discovery
        .get(&bound.name)
        .cloned()
        .map(Some)
        .ok_or_else(|| SdkError::config(format!("agent profile '{}' is not available", bound.name)))
}

/// Resolve the bound main-agent profile, recording a durable note on failure.
pub(crate) fn resolve_main_profile_or_note(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
) -> SdkResult<Option<omnicode_subagent::AgentProfile>> {
    match resolve_main_profile(handle, config, cwd) {
        Ok(profile) => Ok(profile),
        Err(err) => {
            let _ = handle.append_event("note", json!({ "error": err.message, "phase": "agent" }));
            Err(err)
        }
    }
}

/// Restrict a registry to a bound main-agent profile's tool allowlist.
pub(crate) fn filter_registry_for_profile(
    registry: &mut Registry,
    profile: &omnicode_subagent::AgentProfile,
) {
    let allowed: Vec<Arc<dyn omnicode_tools::Tool>> = registry
        .list()
        .iter()
        .filter(|entry| profile.tool_allowed(&entry.meta.name))
        .map(|entry| entry.tool.clone())
        .collect();
    let mut filtered = Registry::new();
    for tool in allowed {
        filtered.register(tool);
    }
    *registry = filtered;
}

/// Render the bound profile's system prompt body over the base system prompt
/// (`${base_prompt}` embeds the base prompt; blank bodies keep the base).
pub(crate) fn render_main_system(
    profile: &omnicode_subagent::AgentProfile,
    base: &str,
    config: &Config,
    cwd: &Path,
    model: &str,
) -> String {
    let identity = config.identity.resolve();
    let mut vars = Vars::new();
    vars.insert("product_name".to_string(), identity.name);
    vars.insert("product_slug".to_string(), identity.slug);
    vars.insert("model".to_string(), model.to_string());
    vars.insert("cwd".to_string(), cwd.display().to_string());
    let rendered = omnicode_subagent::render_agent_body_trimmed(&profile.body, &vars, base);
    if rendered.trim().is_empty() {
        base.to_string()
    } else {
        rendered
    }
}

/// Extra tool-context facts for the main agent's `Agent` tool: top-level
/// background default, concurrency limit and vision capability flag.
pub(crate) fn subagent_extra_facts(
    config: &Config,
) -> std::collections::BTreeMap<String, serde_json::Value> {
    let mut facts = std::collections::BTreeMap::new();
    facts.insert("subagent_background_by_default".into(), json!(true));
    facts.insert(
        "subagent_max_concurrent_children".into(),
        json!(config.subagent.resolve_max_concurrent_children()),
    );
    let vision = std::env::var("OMNICODE_SUBAGENT_VISION")
        .ok()
        .is_some_and(|v| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )
        });
    facts.insert("subagent_vision".into(), json!(vision));
    facts
}

/// Append a background handoff as a synthetic user message (unit-test seam).
pub fn append_synthetic_result(
    handle: &SessionHandle,
    text: &str,
) -> SdkResult<crate::events::SdkEvent> {
    handle.append_event(
        "prompt_submitted",
        json!({ "text": text, "synthetic": true, "source": "subagent" }),
    )
}
