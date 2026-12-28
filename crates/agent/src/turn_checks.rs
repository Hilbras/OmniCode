//! Per-call admission checks that run before a tool call is scheduled:
//! unknown tool, deferred-tool gating, active-skill grants and the plan-mode
//! write guard. Each returns `Some(message)` to refuse the call with a
//! model-visible error result.

use omnicode_providers::ToolCallOut;
use omnicode_tools::registry::Registry;

use crate::AgentConfig;
use crate::grant::{SkillGrant, deferred_ready};

/// Refusal message for a tool absent from the registry: the subagent
/// allowlist copy when explicitly denied, otherwise the generic unknown copy.
pub(crate) fn missing_tool_message(config: &AgentConfig, name: &str) -> String {
    if config.denied_tools.iter().any(|denied| denied == name) {
        format!("tool '{name}' is not allowed for this agent")
    } else {
        format!("unknown tool '{name}'")
    }
}

/// Run all pre-scheduling checks for one tool call.
pub(crate) fn deny_reason(
    registry: &Registry,
    call: &ToolCallOut,
    config: &AgentConfig,
    grant: Option<&SkillGrant>,
    active_deferred: &[String],
) -> Option<String> {
    let meta = registry.resolve(&call.name).map(|e| e.meta.clone());
    let Some(meta) = meta else {
        return Some(missing_tool_message(config, &call.name));
    };
    // Tool allowlist (e.g. `/btw` side questions allow only read-only tools).
    if let Some(allowed) = &config.allowed_tools
        && !allowed.iter().any(|n| n == &meta.name)
    {
        return Some(
            "Only the read-only tools Read, Grep, and Glob are available for side questions. Other tool calls are disabled.".to_string(),
        );
    }
    // Deferred tools (MCP servers marked `deferred`) stay hidden from the
    // model until `SelectTools` activates them.
    if !deferred_ready(&meta.name, meta.disclosure, active_deferred) {
        return Some(format!(
            "tool '{}' is deferred; call SelectTools with [\"{}\"] first, then call the tool.",
            meta.name, meta.name
        ));
    }
    // Active-skill tool grant (old `SkillToolEnforcer.enforceTool`): a call
    // outside the grant is refused, not just hidden.
    if let Some(active) = grant
        && !active.allows(&meta.name)
    {
        return Some(active.deny_message(&meta.name));
    }
    // Plan mode write guard (old `PlanService.guardToolExecution`): tools that
    // write workspace files are vetoed with an explicit message.
    if config.plan_mode && crate::plan::blocks_plan_write(registry, call, config) {
        return Some(crate::plan::write_denied_message(config));
    }
    if config.plan_mode && crate::plan::blocks_plan_tool(&meta.name) {
        return Some(format!(
            "Tool '{}' is blocked while plan mode is active. Call ExitPlanMode first.",
            meta.name
        ));
    }
    None
}

/// Old `AgentSwarmService.onBeforeExecuteTool` veto: an `AgentSwarm` call must
/// be the only tool call in its model response, one swarm at a time.
pub(crate) fn agent_swarm_batch_violation(calls: &[ToolCallOut]) -> Option<String> {
    let swarm_count = calls
        .iter()
        .filter(|call| call.name == "AgentSwarm")
        .count();
    if swarm_count == 0 || (swarm_count == 1 && calls.len() == 1) {
        return None;
    }
    if swarm_count > 1 {
        let mixed = if calls.len() > swarm_count {
            " AgentSwarm also must not be combined with other tools in the same response."
        } else {
            ""
        };
        return Some(format!(
            "AgentSwarm must be called one swarm at a time. Multiple AgentSwarm calls are not forbidden, but issue them sequentially: call one AgentSwarm, wait for its result, then call the next; or merge the work into a single AgentSwarm when one swarm can cover it.{mixed}"
        ));
    }
    Some(
        "AgentSwarm must be the only tool call in a model response. Retry with a single AgentSwarm call by itself, then call any other tools after it returns."
            .to_string(),
    )
}
