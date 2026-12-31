//! Foreground/background child execution: filtered registry, depth/role
//! wiring, hooks → child wire log + registry heartbeat, timeout/cancel/stop,
//! task draining and lifecycle events.

use std::sync::Arc;
use std::time::Duration;

use omnicode_agent::{AgentConfig, AgentEvent, TurnOutcome, run_turn};
use omnicode_providers::Message;
use omnicode_tools::InlineTaskManager;
use omnicode_tools::SubagentOutcome;
use omnicode_tools::task_port::TaskPort;
use serde_json::json;

use super::runner_hooks::{
    RunnerHooks, child_registry, child_system, denied_tools, last_assistant_text,
    orchestrator_type_filter, stop_tasks, turn_error, wait_child_tasks,
};
use crate::depth::{AgentRole, DELEGATE_BLOCKED_TOOLS};
use crate::events;
use crate::model::ChildModelContext;
use crate::registry::AgentStatus;
use crate::runner::{Prepared, SubagentRunner};

impl SubagentRunner {
    pub(crate) async fn execute_prepared(
        &self,
        prepared: Prepared,
        background: bool,
    ) -> Result<SubagentOutcome, String> {
        let settings = self.settings();
        let agent_id = prepared.agent_id.clone();
        let profile = prepared.profile.clone();
        let binding = prepared.binding.clone();
        let description = prepared.description.clone();
        let prompt = prepared.prompt.clone();
        let resumed = prepared.resumed;
        let depth = prepared.depth;
        let role = prepared.role;

        let system = child_system(&profile, settings);
        let registry = child_registry(&profile, &settings.base_registry, role);
        let mut denied = denied_tools(&profile, &settings.base_registry, role);
        for name in DELEGATE_BLOCKED_TOOLS {
            if !denied.iter().any(|n| n == name) {
                denied.push((*name).to_string());
            }
        }
        if role == AgentRole::Leaf && !denied.iter().any(|n| n == "Agent") {
            denied.push("Agent".to_string());
        }
        let task_port: Arc<dyn TaskPort> = Arc::new(InlineTaskManager::new());
        let child_cancel = prepared.cancel.clone();
        let mut config = AgentConfig::new(&settings.cwd, &binding.model);
        config.provider = binding.provider.clone();
        config.effort = binding.effort.clone();
        config.system = Some(system);
        config.permission_mode = settings.permission_mode.clone();
        config.plan_mode = settings.plan_mode;
        config.plan_file = settings.plan_file.clone();
        config.hard_deny = settings.hard_deny.clone();
        config.home = settings.home.clone();
        config.session_approved = settings.session_approved.clone();
        config.shell_policy = settings.shell_policy.clone();
        config.statement_policy = settings.statement_policy.clone();
        config.file_cache = settings.file_cache.clone();
        config.spill_dir = settings.spill_dir.clone();
        config.session_dir = settings
            .session_dir
            .as_ref()
            .map(|dir| dir.join("agents").join(&agent_id));
        config.hint_cache = settings.hint_cache.clone();
        config.notify_user = settings.notify_user;
        config.web_search_port = settings.web_search_port.clone();
        config.search_port = settings.search_port.clone();
        config.media_port = settings.media_port.clone();
        config.lsp_port = settings.lsp_port.clone();
        config.fetch_url_port = settings.fetch_url_port.clone();
        config.todos = settings.todos.clone();
        config.max_steps = settings.max_steps;
        config.budget = settings.turn_budget.clone();
        config
            .extra_facts
            .insert("subagent_background_by_default".into(), json!(false));
        config.extra_facts.insert(
            "subagent_max_concurrent_children".into(),
            json!(settings.max_concurrent_children),
        );
        config
            .extra_facts
            .insert("subagent_depth".into(), json!(depth));
        config
            .extra_facts
            .insert("subagent_role".into(), json!(role.as_str()));
        let model_info = settings.model.model_info(&binding.provider, &binding.model);
        let media_capability = model_info
            .as_ref()
            .map(|info| info.capabilities)
            .unwrap_or_else(|| {
                omnicode_providers::model_capability(&binding.provider, &binding.model)
            });
        if config.max_tokens.is_none() {
            config.max_tokens = model_info
                .as_ref()
                .and_then(|info| info.max_output)
                .map(|tokens| tokens.min(u64::from(u32::MAX)) as u32);
        }
        if config.effort.is_none() {
            config.effort = model_info
                .as_ref()
                .and_then(|info| info.thinking_effort.clone());
        }
        config
            .extra_facts
            .insert("model_image_in".into(), json!(media_capability.image_in));
        config
            .extra_facts
            .insert("model_video_in".into(), json!(media_capability.video_in));
        config.denied_tools = denied;
        config.task_port = Some(task_port.clone());
        config.cancel = child_cancel.clone();
        config.steer = Some(prepared.steer.clone());
        config.subagent_port = None;
        config.hooks = settings.hooks.clone();
        if role == AgentRole::Orchestrator {
            let mut child_settings = settings.clone();
            child_settings.parent_agent = agent_id.clone();
            child_settings.depth = depth;
            child_settings.parent_cancel = child_cancel.clone();
            child_settings.allowed_subagent_types = Some(orchestrator_type_filter(&profile));
            child_settings.session_approved = config.session_approved.clone();
            config.subagent_port = Some(Arc::new(SubagentRunner::new(child_settings)));
        }

        let ctx = ChildModelContext {
            agent_id: agent_id.clone(),
            binding: binding.clone(),
            cancel: child_cancel.clone(),
            session_approved: settings.session_approved.clone(),
            credential: prepared.credential.clone(),
        };
        let hooks = RunnerHooks {
            model: settings.model.clone(),
            ctx,
            session_id: settings.session_id.clone(),
            store: settings.store.clone(),
            registry: settings.registry.clone(),
        };
        let mut history = prepared.prior_history;
        history.push(Message::user(&prompt));
        let mut emits: Vec<AgentEvent> = Vec::new();
        let registry_arc = Arc::new(registry);
        let timeout_ms = prepared.timeout_ms;
        let parent_cancel = settings.parent_cancel.clone();
        let mut parent_cancelled = false;

        let result = {
            let work = async {
                let result =
                    run_turn(&config, registry_arc, &hooks, &mut history, &mut emits).await;
                if result.outcome == TurnOutcome::Cancelled
                    || settings.registry.stop_requested(&agent_id)
                {
                    stop_tasks(&task_port);
                }
                let wait = wait_child_tasks(task_port.clone()).await;
                (result, wait)
            };
            tokio::pin!(work);
            let running = async {
                loop {
                    tokio::select! {
                        biased;
                        _ = parent_cancel.cancelled(), if !parent_cancelled => {
                            parent_cancelled = true;
                            child_cancel.cancel();
                        }
                        res = &mut work => break res,
                    }
                }
            };
            if let Some(ms) = timeout_ms {
                match tokio::time::timeout(Duration::from_millis(ms), running).await {
                    Ok(value) => value,
                    Err(_) => {
                        child_cancel.cancel();
                        stop_tasks(&task_port);
                        let err = format!("subagent timeout after {ms} ms");
                        let _ = self.fail(&agent_id, &profile.name, &description, &err);
                        self.deliver_background(
                            background,
                            &events::synthetic_result_message(&agent_id, &format!("failed: {err}")),
                        );
                        return Err(err);
                    }
                }
            } else {
                running.await
            }
        };
        let (turn, task_wait) = result;
        let outcome = |status: &str, result: String| SubagentOutcome {
            agent_id: agent_id.clone(),
            subagent_type: profile.name.clone(),
            description: description.clone(),
            provider: binding.provider.clone(),
            model: binding.model.clone(),
            status: status.into(),
            resumed,
            result,
            role: role.as_str().into(),
            depth,
        };
        if settings.registry.stop_requested(&agent_id) {
            stop_tasks(&task_port);
            let text = last_assistant_text(&turn.events);
            let mut payload = events::completed_payload(
                &agent_id,
                &profile.name,
                &description,
                &settings.parent_agent,
                &text,
                serde_json::to_value(turn.usage).ok(),
            );
            payload["stopped"] = json!(true);
            let _ = events::append_parent_event(
                &settings.store,
                &settings.session_id,
                &settings.parent_agent,
                settings.parent_event_sink.as_ref(),
                events::AGENT_COMPLETED,
                payload,
            );
            settings
                .registry
                .complete(&agent_id, AgentStatus::Stopped, Some(text.clone()), None);
            return Ok(outcome("stopped", text));
        }
        if parent_cancelled {
            child_cancel.cancel();
            stop_tasks(&task_port);
            let err = "subagent cancelled".to_string();
            let _ = self.fail(&agent_id, &profile.name, &description, &err);
            self.deliver_background(
                background,
                &events::synthetic_result_message(&agent_id, &format!("failed: {err}")),
            );
            return Err(err);
        }
        if let Err(err) = task_wait {
            let _ = self.fail(&agent_id, &profile.name, &description, &err);
            self.deliver_background(
                background,
                &events::synthetic_result_message(&agent_id, &format!("failed: {err}")),
            );
            return Err(err);
        }
        match turn.outcome {
            TurnOutcome::Failed | TurnOutcome::Cancelled | TurnOutcome::BudgetReached => {
                let err = turn_error(&turn, turn.outcome);
                let _ = self.fail(&agent_id, &profile.name, &description, &err);
                self.deliver_background(
                    background,
                    &events::synthetic_result_message(&agent_id, &format!("failed: {err}")),
                );
                Err(err)
            }
            _ => {
                let text = last_assistant_text(&turn.events);
                events::append_parent_event(
                    &settings.store,
                    &settings.session_id,
                    &settings.parent_agent,
                    settings.parent_event_sink.as_ref(),
                    events::AGENT_COMPLETED,
                    events::completed_payload(
                        &agent_id,
                        &profile.name,
                        &description,
                        &settings.parent_agent,
                        &text,
                        serde_json::to_value(turn.usage).ok(),
                    ),
                )?;
                settings.registry.complete(
                    &agent_id,
                    AgentStatus::Completed,
                    Some(text.clone()),
                    None,
                );
                self.deliver_background(
                    background,
                    &events::synthetic_result_message(&agent_id, &text),
                );
                Ok(outcome("completed", text))
            }
        }
    }

    pub(crate) fn fail(
        &self,
        agent_id: &str,
        subagent_type: &str,
        description: &str,
        error: &str,
    ) -> Result<(), String> {
        let settings = self.settings();
        events::append_parent_event(
            &settings.store,
            &settings.session_id,
            &settings.parent_agent,
            settings.parent_event_sink.as_ref(),
            events::AGENT_FAILED,
            events::failed_payload(
                agent_id,
                subagent_type,
                description,
                &settings.parent_agent,
                error,
            ),
        )?;
        settings
            .registry
            .complete(agent_id, AgentStatus::Failed, None, Some(error.to_string()));
        Ok(())
    }

    fn deliver_background(&self, background: bool, text: &str) {
        if background && let Some(delivery) = &self.settings().background_delivery {
            delivery(text.to_string());
        }
    }
}
