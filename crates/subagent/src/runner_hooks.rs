//! Runner hooks (child wire log + registry heartbeat) and execution helpers:
//! tool filtering by role/profile, output extraction and task draining.

use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use omnicode_agent::{
    AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks, TurnOutcome, TurnResult,
};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_session::SessionStore;
use omnicode_tools::registry::Registry;
use omnicode_tools::task_port::{TaskPort, TaskStatus};

use crate::depth::{AgentRole, DELEGATE_BLOCKED_TOOLS, DELEGATE_LEAF_BLOCKED_TOOLS};
use crate::events;
use crate::model::ChildModelContext;
use crate::profile::{AgentProfile, ToolFilter};
use crate::registry::AgentRegistry;
use crate::template::render_agent_body_trimmed;

pub(crate) struct RunnerHooks {
    pub(crate) model: Arc<dyn crate::model::ChildModel>,
    pub(crate) ctx: ChildModelContext,
    pub(crate) session_id: String,
    pub(crate) store: Arc<Mutex<SessionStore>>,
    pub(crate) registry: Arc<AgentRegistry>,
}

impl TurnHooks for RunnerHooks {
    fn model_call(
        &self,
        request: ModelRequest,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>> {
        self.registry
            .heartbeat(&self.ctx.agent_id, Some("model call"), false);
        self.model.call(&self.ctx, request)
    }

    fn approve(
        &self,
        prompt: ApprovalPrompt,
    ) -> Pin<Box<dyn Future<Output = ApprovalOutcome> + Send + '_>> {
        self.registry
            .heartbeat(&self.ctx.agent_id, Some("awaiting approval"), false);
        self.model.approve(&self.ctx, prompt)
    }

    fn streams_deltas_live(&self) -> bool {
        self.model.streams_deltas_live()
    }

    fn on_event(&self, event: &AgentEvent) {
        if matches!(event.kind.as_str(), "assistant_delta" | "turn_step") {
            self.registry.heartbeat(&self.ctx.agent_id, None, false);
            self.model.on_event(&self.ctx.agent_id, event);
            return;
        }
        if event.kind == "tool_call" {
            let names: Vec<String> = event
                .payload
                .get("calls")
                .and_then(|v| v.as_array())
                .map(|calls| {
                    calls
                        .iter()
                        .filter_map(|c| c.get("name").and_then(|n| n.as_str()))
                        .map(str::to_string)
                        .collect()
                })
                .unwrap_or_default();
            let progress = format!("tools: {}", names.join(", "));
            for _ in 0..names.len().max(1) {
                self.registry
                    .heartbeat(&self.ctx.agent_id, Some(&progress), true);
            }
        } else {
            self.registry
                .heartbeat(&self.ctx.agent_id, Some(&event.kind), false);
        }
        let _ = events::append_event(
            &self.store,
            &self.session_id,
            &self.ctx.agent_id,
            &event.kind,
            event.payload.clone(),
        );
        self.model.on_event(&self.ctx.agent_id, event);
    }
}

pub(crate) fn tool_allowed(profile: &AgentProfile, name: &str, role: AgentRole) -> bool {
    if DELEGATE_BLOCKED_TOOLS.contains(&name) {
        return false;
    }
    if DELEGATE_LEAF_BLOCKED_TOOLS.contains(&name) && role != AgentRole::Orchestrator {
        return false;
    }
    // The profile allowlist/disallowedTools always applies, including for
    // orchestrator-role children.
    profile.tool_allowed(name)
}

pub(crate) fn denied_tools(
    profile: &AgentProfile,
    base: &Registry,
    role: AgentRole,
) -> Vec<String> {
    let mut denied: Vec<String> = base
        .names()
        .into_iter()
        .filter(|name| !tool_allowed(profile, name, role))
        .map(str::to_string)
        .collect();
    if !tool_allowed(profile, "Agent", role) && !denied.iter().any(|n| n == "Agent") {
        denied.push("Agent".into());
    }
    if !tool_allowed(profile, "AgentSwarm", role) && !denied.iter().any(|n| n == "AgentSwarm") {
        denied.push("AgentSwarm".into());
    }
    denied
}

pub(crate) fn child_registry(profile: &AgentProfile, base: &Registry, role: AgentRole) -> Registry {
    let mut registry = Registry::new();
    for entry in base.list() {
        if tool_allowed(profile, &entry.meta.name, role) {
            registry.register(entry.tool.clone());
        }
    }
    registry
}

pub(crate) fn orchestrator_type_filter(profile: &AgentProfile) -> ToolFilter {
    if profile.subagents.is_none() {
        crate::builtins::default_subagents_filter()
    } else {
        profile.subagents.clone()
    }
}

pub(crate) fn child_system(
    profile: &AgentProfile,
    settings: &crate::runner::SubagentSettings,
) -> String {
    let rendered = render_agent_body_trimmed(&profile.body, &settings.vars, &settings.base_prompt);
    if rendered.trim().is_empty() {
        format!("You are the {} subagent.", profile.name)
    } else {
        rendered
    }
}

pub(crate) fn last_assistant_text(events: &[AgentEvent]) -> String {
    events
        .iter()
        .rev()
        .filter(|event| event.kind == "assistant_message")
        .find_map(|event| {
            event
                .payload
                .get("text")
                .and_then(|v| v.as_str())
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string)
        })
        .unwrap_or_default()
}

pub(crate) fn turn_error(turn: &TurnResult, outcome: TurnOutcome) -> String {
    turn.events
        .iter()
        .rev()
        .filter(|event| event.kind == "note")
        .find_map(|event| {
            event
                .payload
                .get("error")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| {
            if outcome == TurnOutcome::Cancelled {
                "subagent cancelled".into()
            } else if outcome == TurnOutcome::BudgetReached {
                turn.events
                    .iter()
                    .rev()
                    .find(|event| event.kind == "budget_reached")
                    .map(|event| {
                        format!(
                            "subagent budget reached ({} {} {}/{})",
                            event.payload["scope"].as_str().unwrap_or("agent"),
                            event.payload["limit"].as_str().unwrap_or("tokens"),
                            event.payload["used"].as_u64().unwrap_or(0),
                            event.payload["limit_value"].as_u64().unwrap_or(0),
                        )
                    })
                    .unwrap_or_else(|| "subagent budget reached".into())
            } else {
                "subagent failed".into()
            }
        })
}

pub(crate) async fn wait_child_tasks(port: Arc<dyn TaskPort>) -> Result<(), String> {
    loop {
        let running: Vec<String> = port
            .list()
            .into_iter()
            .filter(|task| matches!(task.status, TaskStatus::Running))
            .map(|task| task.task_id)
            .collect();
        if running.is_empty() {
            return Ok(());
        }
        for task_id in running {
            let port = port.clone();
            let wait_id = task_id.clone();
            tokio::task::spawn_blocking(move || port.wait(&wait_id, 250))
                .await
                .map_err(|e| format!("task wait failed: {e}"))?;
        }
    }
}

pub(crate) fn stop_tasks(port: &Arc<dyn TaskPort>) {
    for task in port.list() {
        if matches!(task.status, TaskStatus::Running) {
            port.stop(&task.task_id);
        }
    }
}
