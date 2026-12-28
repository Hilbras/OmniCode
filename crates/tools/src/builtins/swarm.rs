//! `AgentSwarm` — launch a batch of subagents from one prompt template and/or
//! resume existing agent ids (old `AgentSwarm` tool; spec 0038b).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::builtins::swarm_args::{DEFAULT_SUBAGENT_TYPE, parse_swarm_args};
use crate::builtins::swarm_exec::{SwarmExecOptions, execute_swarm};
use crate::builtins::swarm_result::{counts, render_results};
use crate::contract::{SideEffect, Tool, ToolAccess, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub const DESCRIPTION: &str = "Launch multiple subagents from one prompt template, existing agent resumes, or both. Use AgentSwarm when many subagents should run the same kind of task over different inputs; the placeholder is exactly `{{item}}` (e.g. prompt_template `Review {{item}}` with items `[\"src/a.ts\", \"src/b.ts\"]` launches two subagents). Use `resume_agent_ids` (map agent id → prompt) to continue existing subagents, optionally combined with `items`. Enforced before any subagent starts: at least 2 items unless resume_agent_ids is provided; prompt_template required with `{{item}}` when items are present; filled prompts must be distinct; total ≤128. Launches ramp 5 immediately then 1 every 700 ms; AgentSwarm must be the only tool call in its model response.";

pub struct AgentSwarmTool {
    meta: ToolMeta,
}

impl Default for AgentSwarmTool {
    fn default() -> Self {
        Self::new()
    }
}

impl AgentSwarmTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "AgentSwarm",
            DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "description": {
                        "type": "string",
                        "description": "Short description for the whole swarm."
                    },
                    "subagent_type": {
                        "type": "string",
                        "description": "Subagent type used for every new subagent spawned from items; defaults to coder when omitted. Resumed subagents keep their original type, so passing subagent_type with resume_agent_ids only affects item-based spawns."
                    },
                    "prompt_template": {
                        "type": "string",
                        "description": "Prompt template for each subagent. The {{item}} placeholder is replaced with each item value."
                    },
                    "items": {
                        "type": "array",
                        "maxItems": 128,
                        "items": {"type": "string"},
                        "description": "Values used to fill {{item}}. Each item launches one new subagent (max 128 total including resumes)."
                    },
                    "resume_agent_ids": {
                        "type": "object",
                        "additionalProperties": {"type": "string"},
                        "description": "Map of existing subagent agent_id to the prompt used to resume that subagent. Resumed subagents launch before new item-based subagents."
                    },
                    "model": {
                        "type": "string",
                        "description": "Model alias for item-spawned subagents (or 'primary'); resumed subagents keep their own model."
                    }
                },
                "required": ["description"]
            }),
        );
        meta.aliases = vec!["agent_swarm".into()];
        meta.read_only = false;
        meta.concurrent_safe = false;
        meta.side_effect = SideEffect::External;
        meta.max_output_bytes = Some(1024 * 1024);
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(AgentSwarmTool::new()));
}

#[async_trait]
impl Tool for AgentSwarmTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, _args: &Value) -> Vec<ToolAccess> {
        vec![ToolAccess::All]
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let parsed = match parse_swarm_args(&args) {
            Ok(parsed) => parsed,
            Err(error) => return ToolResult::err(error),
        };
        let Some(port) = ctx.subagent_port.clone() else {
            return ToolResult::err(
                "subagents are not available (no host subagent runner configured).",
            );
        };
        if let Some(swarm) = &ctx.swarm_port
            && let Err(error) = swarm.enter_tool_mode()
        {
            return ToolResult::err(error);
        }
        let timeout_ms = ctx.facts.get("swarm_timeout_ms").and_then(Value::as_u64);
        let max_concurrency = ctx
            .facts
            .get("swarm_max_concurrency")
            .and_then(Value::as_u64)
            .map(|value| value as usize);
        let rows = execute_swarm(
            ctx,
            parsed,
            port,
            SwarmExecOptions {
                timeout_ms,
                max_concurrency,
            },
        )
        .await;
        let content = render_results(&rows);
        let (completed, failed, aborted) = counts(&rows);
        let mut result = ToolResult::ok(content);
        result.metadata = Some(json!({
            "total": rows.len(),
            "completed": completed,
            "failed": failed,
            "aborted": aborted,
            "subagent_type": DEFAULT_SUBAGENT_TYPE,
        }));
        result
    }
}
