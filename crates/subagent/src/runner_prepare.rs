//! Subagent spawn preparation: validation, depth/role, profile/model
//! resolution, registry reservation and spawn event (specs 0019b/c).

use omnicode_agent::{CancelToken, SteerInbox};
use omnicode_protocol::AgentId;
use omnicode_tools::SubagentRequest;

use crate::depth::role_for_depth;
use crate::events;
use crate::history::child_history;
use crate::registry::AgentStatus;
use crate::runner::{DEFAULT_SUBAGENT_TYPE, Prepared, SubagentRunner, SubagentSettings};

impl SubagentRunner {
    pub(crate) fn prepare(&self, request: &SubagentRequest) -> Result<Prepared, String> {
        let settings = self.settings();
        let prompt = request.prompt.trim();
        if prompt.is_empty() {
            return Err("prompt must not be empty.".into());
        }
        let description = request.description.trim();
        let words = description.split_whitespace().count();
        // Swarm child descriptions carry "<swarm description> #<n> (<type>)"
        // and are exempt from the single-Agent 3-5 word rule.
        if request.swarm_index.is_none() && !(3..=5).contains(&words) {
            return Err(format!(
                "description must be 3-5 words (got {words} words)."
            ));
        }
        if settings.depth >= settings.max_spawn_depth {
            return Err(format!(
                "delegation depth limit reached (depth={}, max_spawn_depth={})",
                settings.depth, settings.max_spawn_depth
            ));
        }
        let child_depth = settings.depth + 1;
        let max_concurrent = if request.swarm_index.is_some() {
            usize::MAX
        } else {
            settings.max_concurrent_children
        };
        let (agent_id, profile, binding, resumed, prior_history, depth, role) = if let Some(
            resume,
        ) =
            request.resume.as_deref()
        {
            if request.subagent_type.is_some() || request.model.is_some() {
                return Err(
                    "resume cannot be combined with subagent_type or model; a resumed agent keeps its original type and model."
                        .into(),
                );
            }
            let agent_id = AgentId::parse(resume.trim())
                .map_err(|_| format!("invalid subagent id '{resume}'"))?
                .as_str()
                .to_string();
            let spawn = events::find_spawn(
                &settings.store,
                &settings.session_id,
                &settings.parent_agent,
                &agent_id,
            )?
            .ok_or_else(|| format!("unknown subagent '{agent_id}'"))?;
            let profile = settings
                .profiles
                .get(&spawn.subagent_type)
                .cloned()
                .ok_or_else(|| format!("unknown subagent type '{}'", spawn.subagent_type))?;
            check_type_allowed(settings, &profile.name)?;
            let records = {
                let store = settings
                    .store
                    .lock()
                    .map_err(|e| format!("session store lock poisoned: {e}"))?;
                store
                    .records(&settings.session_id, &agent_id)
                    .map_err(|e| e.to_string())?
            };
            if records.is_empty() {
                return Err(format!("unknown subagent '{agent_id}'"));
            }
            let history = child_history(&records);
            let status = settings.registry.status(&agent_id);
            if let Some(status) = status
                && status == AgentStatus::Running
            {
                return Err(format!(
                    "subagent '{agent_id}' is still running; use action='steer'"
                ));
            }
            let (role, depth) = settings.registry.role_depth(&agent_id).unwrap_or_else(|| {
                (
                    role_for_depth(
                        child_depth,
                        settings.max_spawn_depth,
                        settings.orchestrator_enabled,
                    ),
                    child_depth,
                )
            });
            (agent_id, profile, spawn.binding, true, history, depth, role)
        } else {
            let type_name = request
                .subagent_type
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(DEFAULT_SUBAGENT_TYPE);
            let profile = settings
                .profiles
                .get(type_name)
                .cloned()
                .ok_or_else(|| format!("unknown subagent type '{type_name}'"))?;
            check_type_allowed(settings, type_name)?;
            let binding = settings
                .model_pool
                .resolve(request.model.as_deref(), &settings.primary_model)?;
            if binding.provider.trim().is_empty() || binding.model.trim().is_empty() {
                return Err("subagent model binding is missing provider or model".into());
            }
            let agent_id = self.allocate_agent_id()?;
            let role = role_for_depth(
                child_depth,
                settings.max_spawn_depth,
                settings.orchestrator_enabled,
            );
            (
                agent_id,
                profile,
                binding,
                false,
                Vec::new(),
                child_depth,
                role,
            )
        };
        let credential = match &settings.credential_pool {
            Some(pool) => pool.lease(&agent_id, &binding)?,
            None => None,
        };
        let cancel = CancelToken::new();
        let steer = SteerInbox::new();
        let transcript = transcript_path(settings, &agent_id);
        if resumed {
            settings.registry.begin_resume(
                &agent_id,
                Some(description),
                cancel.clone(),
                steer.clone(),
                max_concurrent,
            )?;
        } else {
            settings.registry.register_new(
                &agent_id,
                &profile.name,
                description,
                &settings.parent_agent,
                depth,
                role,
                &binding.provider,
                &binding.model,
                prompt,
                Some(transcript.clone()),
                cancel.clone(),
                steer.clone(),
                max_concurrent,
            )?;
        }
        if let Err(err) = events::append_event(
            &settings.store,
            &settings.session_id,
            &agent_id,
            "prompt_submitted",
            serde_json::json!({
                "text": prompt,
                "subagent_type": profile.name,
                "resumed": resumed,
            }),
        ) {
            settings.registry.discard(&agent_id);
            return Err(err);
        }
        let mut spawn_payload = events::spawn_payload(
            &agent_id,
            &profile.name,
            description,
            &settings.parent_agent,
            &binding,
            resumed,
            depth,
            role.as_str(),
            request.parent_tool_call_id.as_deref(),
            request.swarm_index,
            request.swarm_item.as_deref(),
        );
        spawn_payload["background"] = serde_json::json!(request.run_in_background);
        if let Err(err) = events::append_parent_event(
            &settings.store,
            &settings.session_id,
            &settings.parent_agent,
            settings.parent_event_sink.as_ref(),
            events::AGENT_SPAWNED,
            spawn_payload,
        ) {
            settings.registry.discard(&agent_id);
            return Err(err);
        }
        Ok(Prepared {
            agent_id,
            profile,
            binding,
            prompt: prompt.to_string(),
            description: description.to_string(),
            resumed,
            prior_history,
            depth,
            role,
            cancel,
            steer,
            credential,
            timeout_ms: request.timeout_ms.or(settings.timeout_ms),
        })
    }
}

fn check_type_allowed(settings: &SubagentSettings, type_name: &str) -> Result<(), String> {
    if let Some(filter) = &settings.allowed_subagent_types
        && !filter.allows(type_name)
    {
        return Err(format!(
            "subagent type '{type_name}' is not allowed by the parent agent"
        ));
    }
    Ok(())
}

fn transcript_path(settings: &SubagentSettings, agent_id: &str) -> String {
    settings
        .store
        .lock()
        .ok()
        .map(|store| {
            store
                .home()
                .join("sessions")
                .join(&settings.session_id)
                .join("agents")
                .join(agent_id)
                .join("wire.jsonl")
                .display()
                .to_string()
        })
        .unwrap_or_default()
}
