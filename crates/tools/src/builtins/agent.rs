//! `Agent` — delegate tasks, batch fan-out, structured outputs and live
//! control of subagents (specs 0019b/c).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::builtins::agent_batch::{self, BatchOptions};
use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::ports::{SubagentOutcome, SubagentRequest};
use crate::registry::Registry;

pub const DEFAULT_SUBAGENT_TYPE: &str = "coder";

pub const DESCRIPTION: &str = "Delegate work to isolated subagents. Each child runs with its own context (only its prompt plus its system frame), its own wire log and its profile's tool allowlist; the parent sees only the call and each child's final handoff. Available types: `coder` (default; edits files and runs commands), `explore` (read-only exploration), `plan` (read-only planning, no shell).

Single task: pass `prompt` + `description` (3-5 words), optional `subagent_type`, `model`, `resume`, `run_in_background`, `images`. Batch: pass `tasks: [{goal, context?, output_schema?, images?, group?}]`; tasks run in parallel up to max_concurrent_children, each child's output_schema is validated and on failure corrected by ONE bounded retry (`schema_valid`/`schema_errors`, raw summary kept), `group` buckets return together. Top-level spawns default to background (results arrive as `[agent-<id>] ...` synthetic user messages); pass run_in_background=false for a foreground wait. Orchestrator children wait by default.

Live control: `action` = spawn (default) | list | steer | stop | continue. `list` shows ids/status/role/progress; `steer` (subagent_id, message) queues a course correction at the child's next tool result; `stop` ends a child early and returns its partial result; `continue` (subagent_id, message) resumes a finished child on its existing context. Resume/continue keep the original type and model and reject subagent_type/model. Children inherit the parent tools minus blocked tools; nested delegation is depth-derived (`leaf` vs `orchestrator`).";

pub struct AgentTool {
    meta: ToolMeta,
}

impl Default for AgentTool {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "Agent",
            DESCRIPTION,
            json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["spawn", "list", "steer", "stop", "continue"],
                        "description": "Default 'spawn'. Live control: list, steer, stop, continue."
                    },
                    "prompt": {"type": "string", "description": "Complete, self-contained task prompt for a single spawn (the child cannot see the parent conversation)."},
                    "description": {"type": "string", "description": "Very short 3-5 word description of the delegated task (required for a single spawn; optional batch label)."},
                    "subagent_type": {"type": "string", "description": "Subagent profile name (default: coder).", "default": DEFAULT_SUBAGENT_TYPE},
                    "resume": {"type": "string", "description": "Existing agent id (agent-<n>) to resume with its previous context and model."},
                    "run_in_background": {"type": "boolean", "description": "Override the top-level background default: true returns immediately and delivers a synthetic user message; false waits for the handoff."},
                    "model": {"type": "string", "description": "Secondary model alias from [secondary_model] or 'primary' (default: pool default or caller model)."},
                    "tasks": {
                        "type": "array",
                        "description": "Batch tasks; each runs in parallel in its own child.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "goal": {"type": "string"},
                                "context": {"type": "string"},
                                "output_schema": {"type": "object"},
                                "images": {"type": "array", "items": {"type": "string"}},
                                "group": {"type": "string"}
                            },
                            "required": ["goal"]
                        }
                    },
                    "images": {"type": "array", "items": {"type": "string"}, "description": "Local image paths or http(s) URLs (max 8 per task; requires vision)."},
                    "group": {"type": "string", "description": "Default result-delivery bucket for batch tasks."},
                    "output_schema": {"type": "object", "description": "JSON Schema for a single-task batch output contract."},
                    "subagent_id": {"type": "string", "description": "Target agent id for action='steer'/'stop'/'continue'."},
                    "message": {"type": "string", "description": "Course correction (steer) or next instruction (continue)."}
                },
                "required": []
            }),
        );
        meta.aliases = vec!["agent".into()];
        meta.read_only = false;
        meta.concurrent_safe = false;
        meta.side_effect = SideEffect::External;
        meta.max_output_bytes = Some(512 * 1024);
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(AgentTool::new()));
}

/// Validate the 3–5 word task description.
pub fn validate_description(raw: &str) -> Result<(), String> {
    let words = raw.split_whitespace().count();
    if (3..=5).contains(&words) {
        Ok(())
    } else {
        Err(format!(
            "description must be 3-5 words (got {words} words)."
        ))
    }
}

fn background_default(ctx: &ToolContext) -> bool {
    ctx.facts
        .get("subagent_background_by_default")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub(super) fn optional_str(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

#[async_trait]
impl Tool for AgentTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let action = optional_str(&args, "action").unwrap_or_else(|| "spawn".into());
        match action.as_str() {
            "spawn" => spawn_action(&args, ctx).await,
            "list" => super::agent_control::list_action(ctx).await,
            "steer" => super::agent_control::steer_action(&args, ctx).await,
            "stop" => super::agent_control::stop_action(&args, ctx).await,
            "continue" => super::agent_control::continue_action(&args, ctx).await,
            other => ToolResult::err(format!(
                "unknown action '{other}'; use spawn, list, steer, stop, or continue."
            )),
        }
    }
}

async fn spawn_action(args: &Value, ctx: &ToolContext) -> ToolResult {
    let Some(port) = &ctx.subagent_port else {
        return ToolResult::err(
            "subagents are not available (no host subagent runner configured).",
        );
    };
    if args.get("tasks").is_some() {
        return batch_spawn_action(args, ctx, port.clone()).await;
    }
    let Some(prompt) = args.get("prompt").and_then(Value::as_str) else {
        return ToolResult::err("missing 'prompt'");
    };
    let prompt = prompt.trim();
    if prompt.is_empty() {
        return ToolResult::err("prompt must not be empty.");
    }
    let Some(description) = args.get("description").and_then(Value::as_str) else {
        return ToolResult::err("missing 'description'");
    };
    let description = description.trim();
    if let Err(e) = validate_description(description) {
        return ToolResult::err(e);
    }
    let resume = optional_str(args, "resume");
    let subagent_type = optional_str(args, "subagent_type");
    let model = optional_str(args, "model");
    if resume.is_some() && (subagent_type.is_some() || model.is_some()) {
        return ToolResult::err(
            "resume cannot be combined with subagent_type or model; a resumed agent keeps its original type and model.",
        );
    }
    let images = match args.get("images") {
        Some(Value::Null) | None => Vec::new(),
        Some(raw) => match agent_batch::validate_images_arg(raw, ctx) {
            Ok(images) => images,
            Err(e) => return ToolResult::err(e),
        },
    };
    let run_in_background = args
        .get("run_in_background")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| background_default(ctx));
    let outcome = match port
        .spawn(SubagentRequest {
            prompt: prompt.to_string(),
            description: description.to_string(),
            subagent_type,
            resume,
            run_in_background,
            model,
            images,
            ..Default::default()
        })
        .await
    {
        Ok(outcome) => outcome,
        Err(e) => return ToolResult::err(e),
    };
    outcome_result(outcome)
}

async fn batch_spawn_action(
    args: &Value,
    ctx: &ToolContext,
    port: std::sync::Arc<dyn crate::ports::SubagentPort>,
) -> ToolResult {
    let tasks = match agent_batch::parse_tasks(args, ctx) {
        Ok(tasks) => tasks,
        Err(e) => return ToolResult::err(e),
    };
    let description = optional_str(args, "description");
    if let Some(desc) = description.as_deref()
        && let Err(e) = validate_description(desc)
    {
        return ToolResult::err(e);
    }
    let run_in_background = args
        .get("run_in_background")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| background_default(ctx));
    let options = BatchOptions {
        subagent_type: optional_str(args, "subagent_type"),
        model: optional_str(args, "model"),
        run_in_background,
    };
    let result = agent_batch::execute_batch(port, tasks, options).await;
    let content = serde_json::to_string_pretty(&result).unwrap_or_else(|_| result.to_string());
    let mut out = ToolResult::ok(content);
    let count = result["results"].as_array().map(Vec::len).unwrap_or(0);
    let groups = result["groups"].as_object().map(|m| m.len()).unwrap_or(0);
    out.output = Some(result);
    out.metadata = Some(json!({"tasks": count, "groups": groups}));
    out
}

pub(super) fn outcome_result(outcome: SubagentOutcome) -> ToolResult {
    let background = outcome.status == "background";
    let mut out = if background {
        ToolResult::ok(format!(
            "Agent {} ({}) started in the background. Its final result will arrive as a synthetic user message [{}].",
            outcome.agent_id, outcome.subagent_type, outcome.agent_id
        ))
    } else if outcome.result.trim().is_empty() {
        ToolResult::ok("(no final message)".to_string())
    } else {
        ToolResult::ok(outcome.result.clone())
    };
    out.output = Some(json!({
        "agent_id": outcome.agent_id,
        "subagent_type": outcome.subagent_type,
        "description": outcome.description,
        "provider": outcome.provider,
        "model": outcome.model,
        "status": outcome.status,
        "resumed": outcome.resumed,
        "role": outcome.role,
        "depth": outcome.depth,
    }));
    out.metadata = Some(json!({
        "agent_id": outcome.agent_id,
        "subagent_type": outcome.subagent_type,
        "status": outcome.status,
        "resumed": outcome.resumed,
        "role": outcome.role,
        "depth": outcome.depth,
    }));
    out
}
