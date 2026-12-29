//! Policy statements (spec 0051b): ordered allow/deny gates for providers,
//! tools, integrations, MCP servers, skills, plugins and web search providers.
//!
//! Evaluation is last-match-wins with `*`/`?` wildcard resources and defaults
//! to allow (not denied). `tool.use` is gate-only: a deny refuses the call
//! before permission policy runs, while an allow never grants permission or
//! turns an `ask` into an `allow`.

use omnicode_tools::contract::{ToolAccess, ToolMeta};
use serde_json::Value;

use crate::policy_algebra::{EvaluateOptions, ignores_case, wildcard_match};

pub const ACTION_PROVIDER_USE: &str = "provider.use";
pub const ACTION_TOOL_USE: &str = "tool.use";
pub const ACTION_INTEGRATION_CONNECT: &str = "integration.connect";
pub const ACTION_INTEGRATION_USE: &str = "integration.use";
pub const ACTION_MCP_USE: &str = "mcp.use";
pub const ACTION_SKILL_USE: &str = "skill.use";
pub const ACTION_PLUGIN_USE: &str = "plugin.use";
pub const ACTION_WEBSEARCH_USE: &str = "websearch.use";

/// Every supported policy statement action.
pub const POLICY_ACTIONS: [&str; 8] = [
    ACTION_PROVIDER_USE,
    ACTION_TOOL_USE,
    ACTION_INTEGRATION_CONNECT,
    ACTION_INTEGRATION_USE,
    ACTION_MCP_USE,
    ACTION_SKILL_USE,
    ACTION_PLUGIN_USE,
    ACTION_WEBSEARCH_USE,
];

/// Message shown/recorded when a policy statement denies an action.
pub const BLOCKED_MESSAGE: &str = "Blocked by configuration policy";

/// Effect of one policy statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatementEffect {
    Allow,
    Deny,
}

impl StatementEffect {
    pub fn as_str(self) -> &'static str {
        match self {
            StatementEffect::Allow => "allow",
            StatementEffect::Deny => "deny",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "allow" => Some(StatementEffect::Allow),
            "deny" => Some(StatementEffect::Deny),
            _ => None,
        }
    }
}

/// One `{effect, action, resource}` policy statement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PolicyStatement {
    pub effect: StatementEffect,
    pub action: String,
    pub resource: String,
}

impl PolicyStatement {
    pub fn new(
        effect: StatementEffect,
        action: impl Into<String>,
        resource: impl Into<String>,
    ) -> Self {
        Self {
            effect,
            action: action.into(),
            resource: resource.into(),
        }
    }

    pub fn allow(action: impl Into<String>, resource: impl Into<String>) -> Self {
        Self::new(StatementEffect::Allow, action, resource)
    }

    pub fn deny(action: impl Into<String>, resource: impl Into<String>) -> Self {
        Self::new(StatementEffect::Deny, action, resource)
    }
}

/// Ordered policy statements evaluated last-match-wins.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StatementPolicy {
    statements: Vec<PolicyStatement>,
}

impl StatementPolicy {
    pub fn new(statements: Vec<PolicyStatement>) -> Self {
        Self { statements }
    }

    pub fn empty() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.statements.is_empty()
    }

    pub fn statements(&self) -> &[PolicyStatement] {
        &self.statements
    }

    fn last_match(
        &self,
        action: &str,
        resource: &str,
        ignore_case: bool,
    ) -> Option<&PolicyStatement> {
        self.statements.iter().rev().find(|statement| {
            statement.action == action && wildcard_match(resource, &statement.resource, ignore_case)
        })
    }

    /// Effect of the last statement matching `(action, resource)`; no match
    /// yields `Allow`. Case handling follows [`ignores_case`] for the action.
    pub fn decision_with(
        &self,
        action: &str,
        resource: &str,
        options: &EvaluateOptions<'_>,
    ) -> StatementEffect {
        let ignore_case = ignores_case(action, Some(resource), options);
        self.last_match(action, resource, ignore_case)
            .map(|statement| statement.effect)
            .unwrap_or(StatementEffect::Allow)
    }

    pub fn decision(&self, action: &str, resource: &str) -> StatementEffect {
        self.decision_with(action, resource, &EvaluateOptions::default())
    }

    pub fn denies_with(&self, action: &str, resource: &str, options: &EvaluateOptions<'_>) -> bool {
        self.decision_with(action, resource, options) == StatementEffect::Deny
    }

    pub fn denies(&self, action: &str, resource: &str) -> bool {
        self.decision(action, resource) == StatementEffect::Deny
    }

    /// Whether an action/resource is not denied by policy (gate semantics:
    /// allow rules never expand permissions).
    pub fn allows_with(&self, action: &str, resource: &str, options: &EvaluateOptions<'_>) -> bool {
        !self.denies_with(action, resource, options)
    }

    pub fn allows(&self, action: &str, resource: &str) -> bool {
        !self.denies(action, resource)
    }

    /// Evaluate `tool.use` for one permission action and concrete resource.
    /// The resource string is `<perm-action>:<resource>`; case sensitivity
    /// follows the permission action/resource, not the literal `tool.use`.
    pub fn tool_decision_with(
        &self,
        permission_action: &str,
        resource: &str,
        options: &EvaluateOptions<'_>,
    ) -> StatementEffect {
        let ignore_case = ignores_case(permission_action, Some(resource), options);
        let subject = format!("{permission_action}:{resource}");
        self.last_match(ACTION_TOOL_USE, &subject, ignore_case)
            .map(|statement| statement.effect)
            .unwrap_or(StatementEffect::Allow)
    }

    pub fn tool_decision(&self, permission_action: &str, resource: &str) -> StatementEffect {
        self.tool_decision_with(permission_action, resource, &EvaluateOptions::default())
    }

    /// Refusal message when any requested resource of a tool call is denied by
    /// a `tool.use` statement; `None` means the tool gate passes (permission
    /// policy still decides ask/allow).
    pub fn tool_use_denied(
        &self,
        meta: &ToolMeta,
        args: &Value,
        accesses: &[ToolAccess],
    ) -> Option<String> {
        self.tool_use_denied_with(meta, args, accesses, &EvaluateOptions::default())
    }

    pub fn tool_use_denied_with(
        &self,
        meta: &ToolMeta,
        args: &Value,
        accesses: &[ToolAccess],
        options: &EvaluateOptions<'_>,
    ) -> Option<String> {
        if self.is_empty() {
            return None;
        }
        let request = tool_use_request(meta, args, accesses);
        for resource in &request.resources {
            if self.tool_decision_with(&request.action, resource, options) == StatementEffect::Deny
            {
                return Some(format!(
                    "tool '{}' is denied by configuration policy",
                    meta.name
                ));
            }
        }
        None
    }
}

/// Permission action + concrete resources for one tool call (`tool.use`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUseRequest {
    pub action: String,
    pub resources: Vec<String>,
}

impl ToolUseRequest {
    pub fn new(action: impl Into<String>, resources: Vec<String>) -> Self {
        Self {
            action: action.into(),
            resources,
        }
    }
}

fn first_string(args: &Value, key: &str) -> Option<String> {
    args.get(key)
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn paths_from(args: &Value, accesses: &[ToolAccess]) -> Vec<String> {
    let mut out = Vec::new();
    for access in accesses {
        if let ToolAccess::File { path, .. } = access
            && !path.is_empty()
            && !out.contains(path)
        {
            out.push(path.clone());
        }
    }
    if out.is_empty()
        && let Some(path) = first_string(args, "path")
    {
        out.push(path);
    }
    if out.is_empty() {
        out.push("*".to_string());
    }
    out
}

/// Map a tool call to the permission action and resource(s) checked against
/// `tool.use <perm-action>:<resource>`:
/// - `Bash` → `shell:<command>`
/// - `Read` → `read:<path>`; `Grep`/`Glob` → `grep:<pattern>`/`glob:<pattern>`
/// - `Write`/`Edit`/`ApplyPatch` → `edit:<path>` (all patch targets);
///   `NotebookEdit` → `read:` for action `read`, else `edit:`
/// - `Skill` → `skill:<name>`; `WebSearch` → `websearch:<query>`
/// - other tools → lowercase tool name with resource `*`.
pub fn tool_use_request(meta: &ToolMeta, args: &Value, accesses: &[ToolAccess]) -> ToolUseRequest {
    let name = meta.name.as_str();
    let lower = name.to_ascii_lowercase();
    match name {
        "Bash" => ToolUseRequest::new(
            "shell",
            vec![first_string(args, "command").unwrap_or_else(|| "*".into())],
        ),
        "Read" => ToolUseRequest::new("read", paths_from(args, accesses)),
        "Write" | "Edit" | "ApplyPatch" => ToolUseRequest::new("edit", paths_from(args, accesses)),
        "NotebookEdit" => {
            let action = if args.get("action").and_then(Value::as_str) == Some("read") {
                "read"
            } else {
                "edit"
            };
            ToolUseRequest::new(action, paths_from(args, accesses))
        }
        "Grep" | "Glob" => ToolUseRequest::new(
            lower,
            vec![first_string(args, "pattern").unwrap_or_else(|| "*".into())],
        ),
        "Skill" => ToolUseRequest::new(
            "skill",
            vec![first_string(args, "name").unwrap_or_else(|| "*".into())],
        ),
        "WebSearch" => ToolUseRequest::new(
            "websearch",
            vec![first_string(args, "query").unwrap_or_else(|| "*".into())],
        ),
        _ => ToolUseRequest::new(lower, vec!["*".to_string()]),
    }
}

/// `integration.use` resource: `<id>#<account>` when an account backs the
/// connection, otherwise the bare integration id (only account-less use).
pub fn integration_resource(integration_id: &str, account: Option<&str>) -> String {
    match account.filter(|value| !value.is_empty()) {
        Some(account) => format!("{integration_id}#{account}"),
        None => integration_id.to_string(),
    }
}
