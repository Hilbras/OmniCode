//! Delegation depth, roles, blocked tools and per-child credential seam
//! (spec 0019c).

use serde::{Deserialize, Serialize};

use crate::pool::ModelBinding;

pub const DEFAULT_MAX_CONCURRENT_CHILDREN: usize = 10;
pub const DEFAULT_MAX_SPAWN_DEPTH: u32 = 1;

/// Tools children never receive (inherited parent toolset minus these).
pub const DELEGATE_BLOCKED_TOOLS: &[&str] = &[
    "AgentSwarm",
    "AskUserQuestion",
    "CronCreate",
    "CronDelete",
    "CronList",
];

/// Tools blocked only for `leaf` children (`orchestrator` children may spawn).
pub const DELEGATE_LEAF_BLOCKED_TOOLS: &[&str] = &["Agent"];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentRole {
    Leaf,
    Orchestrator,
}

impl AgentRole {
    pub fn as_str(self) -> &'static str {
        match self {
            AgentRole::Leaf => "leaf",
            AgentRole::Orchestrator => "orchestrator",
        }
    }
}

/// Depth-derived role: a child may delegate iff the orchestrator kill switch
/// is on and depth budget remains below `max_spawn_depth`.
pub fn role_for_depth(
    child_depth: u32,
    max_spawn_depth: u32,
    orchestrator_enabled: bool,
) -> AgentRole {
    if orchestrator_enabled && child_depth < max_spawn_depth {
        AgentRole::Orchestrator
    } else {
        AgentRole::Leaf
    }
}

/// Whether a tool name is blocked for a child of `role` (before profile
/// filters are applied).
pub fn blocked_for_role(name: &str, role: AgentRole) -> bool {
    DELEGATE_BLOCKED_TOOLS.contains(&name)
        || (role == AgentRole::Leaf && DELEGATE_LEAF_BLOCKED_TOOLS.contains(&name))
}

/// Per-child credential lease (provider/base-url/api-key override seam).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChildCredential {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key: Option<String>,
}

/// Host-injected per-child credential pool. `Ok(None)` inherits the parent.
pub trait CredentialPool: Send + Sync {
    fn lease(
        &self,
        _agent_id: &str,
        _binding: &ModelBinding,
    ) -> Result<Option<ChildCredential>, String> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_depth_and_blocked_tools() {
        assert_eq!(role_for_depth(1, 1, true), AgentRole::Leaf);
        assert_eq!(role_for_depth(1, 2, true), AgentRole::Orchestrator);
        assert_eq!(role_for_depth(2, 2, true), AgentRole::Leaf);
        assert_eq!(role_for_depth(1, 3, false), AgentRole::Leaf);
        assert!(blocked_for_role("AskUserQuestion", AgentRole::Orchestrator));
        assert!(blocked_for_role("AgentSwarm", AgentRole::Orchestrator));
        assert!(blocked_for_role("Agent", AgentRole::Leaf));
        assert!(!blocked_for_role("Agent", AgentRole::Orchestrator));
        assert!(!blocked_for_role("Read", AgentRole::Leaf));
    }
}
