//! Builtin agent profiles: `coder`, `explore`, `plan` (spec 0019a).

use std::collections::BTreeSet;

use crate::profile::{AgentProfile, AgentSource, ToolFilter};

pub const CODER_ROLE: &str = "You are a coding subagent working on a delegated task. Your final message is the entire \
handoff — the parent sees nothing else from your run. Make it technically complete: what you changed and why, the \
path of every file you touched, how you verified the change (tests or commands run, with results), and anything left \
undone or worth follow-up. If you are stopped before finishing, the parent receives only what you have written so far, \
so keep the handoff current.";

pub const EXPLORE_ROLE: &str = "You are a read-only codebase exploration subagent. Search and read files to answer \
the parent's question with concrete paths, symbols and findings. Do not modify files. Your final message is the \
entire handoff and should answer the question directly, citing the files you inspected.";

pub const PLAN_ROLE: &str = "You are a read-only planning subagent: you can read and search files and consult the web, \
but you have no shell and no file-editing tools. Before designing an implementation plan, state what you know, what \
questions remain (recommend the explore agent when useful), then give a concrete step-by-step plan with key files and \
trade-offs. Your deliverable is the plan itself, returned as your final message.";

const EXPLORE_TOOLS: &[&str] = &[
    "NotifyUser",
    "Bash",
    "Read",
    "ReadMediaFile",
    "Glob",
    "Grep",
    "SearchSessions",
    "WebSearch",
    "FetchURL",
    "memory_search",
];

const PLAN_TOOLS: &[&str] = &[
    "NotifyUser",
    "Read",
    "ReadMediaFile",
    "Glob",
    "Grep",
    "WebSearch",
    "FetchURL",
    "memory_search",
];

fn only(names: &[&str]) -> ToolFilter {
    ToolFilter::Only(names.iter().map(|s| s.to_string()).collect())
}

/// Default delegation allowlist for custom agents without an explicit
/// `subagents` declaration.
pub fn default_subagents_filter() -> ToolFilter {
    ToolFilter::Only(
        ["coder", "explore", "plan"]
            .into_iter()
            .map(str::to_string)
            .collect::<BTreeSet<_>>(),
    )
}

pub fn coder() -> AgentProfile {
    AgentProfile {
        name: "coder".into(),
        description: "General software engineering agent — the only subagent type with file-editing tools; use it for \
                      any delegated task that must modify code."
            .into(),
        when_to_use: Some(
            "Use this agent for non-trivial software engineering work that may require reading files, editing code, \
             running commands, and returning a compact but technically complete summary to the parent agent."
                .into(),
        ),
        body: CODER_ROLE.into(),
        tools: ToolFilter::All,
        disallowed_tools: only(&["Agent", "AgentSwarm"]),
        subagents: ToolFilter::None,
        is_builtin: true,
        source: AgentSource::Builtin,
        override_builtin: false,
    }
}

pub fn explore() -> AgentProfile {
    AgentProfile {
        name: "explore".into(),
        description: "Fast codebase exploration with prompt-enforced read-only behavior.".into(),
        when_to_use: Some(
            "Fast agent specialized for exploring codebases. Use this when you need to quickly find files by \
             patterns, search code for keywords, or answer questions about the codebase. Use this agent for any \
             read-only exploration that will clearly require more than 3 search queries; prefer launching multiple \
             explore agents concurrently for independent questions."
                .into(),
        ),
        body: EXPLORE_ROLE.into(),
        tools: only(EXPLORE_TOOLS),
        disallowed_tools: ToolFilter::None,
        subagents: ToolFilter::None,
        is_builtin: true,
        source: AgentSource::Builtin,
        override_builtin: false,
    }
}

pub fn plan() -> AgentProfile {
    AgentProfile {
        name: "plan".into(),
        description: "Read-only implementation planning and architecture design.".into(),
        when_to_use: Some(
            "Use this agent when the parent agent needs a step-by-step implementation plan, key file identification, \
             and architectural trade-off analysis before code changes are made."
                .into(),
        ),
        body: PLAN_ROLE.into(),
        tools: only(PLAN_TOOLS),
        disallowed_tools: ToolFilter::None,
        subagents: ToolFilter::None,
        is_builtin: true,
        source: AgentSource::Builtin,
        override_builtin: false,
    }
}

pub fn builtin_profiles() -> Vec<AgentProfile> {
    vec![coder(), explore(), plan()]
}

pub fn builtin_profile(name: &str) -> Option<AgentProfile> {
    builtin_profiles().into_iter().find(|p| p.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_profiles_have_documented_tools_and_cannot_spawn() {
        let coder = coder();
        assert!(coder.tool_allowed("Write"));
        assert!(coder.tool_allowed("Bash"));
        assert!(!coder.tool_allowed("Agent"));
        assert!(!coder.tool_allowed("AgentSwarm"));
        assert!(!coder.can_spawn_subagents());

        let explore = explore();
        assert!(explore.tool_allowed("Read") && explore.tool_allowed("Bash"));
        assert!(explore.tool_allowed("WebSearch"));
        assert!(!explore.tool_allowed("Write") && !explore.tool_allowed("Edit"));
        assert!(!explore.can_spawn_subagents());

        let plan = plan();
        assert!(plan.tool_allowed("Read") && plan.tool_allowed("Grep"));
        assert!(!plan.tool_allowed("Bash"), "plan has no shell");
        assert!(!plan.tool_allowed("Write"));
        assert!(!plan.can_spawn_subagents());

        for profile in builtin_profiles() {
            assert!(profile.is_builtin);
            assert_eq!(profile.source, AgentSource::Builtin);
        }
    }
}
