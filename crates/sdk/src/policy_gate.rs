//! Policy statement gates (spec 0051b): bridges config `[policy]` statements
//! into the agent evaluator and applies them to provider, tool, MCP, skill,
//! plugin, web search and integration entry points.

use std::sync::Arc;

use async_trait::async_trait;
use omnicode_agent::{
    ACTION_INTEGRATION_CONNECT, ACTION_INTEGRATION_USE, ACTION_MCP_USE, ACTION_PLUGIN_USE,
    ACTION_PROVIDER_USE, ACTION_SKILL_USE, ACTION_WEBSEARCH_USE, PolicyStatement, StatementEffect,
    StatementPolicy, integration_resource,
};
use omnicode_config::{Config, PolicyEffect};
use omnicode_skills::Skill;
use omnicode_tools::{ToolAccess, ToolMeta, WebSearchPort, WebSearchRequest, WebSearchResponse};
use serde_json::Value;

/// Default provider id used when a host web-search port has no explicit id.
pub const DEFAULT_WEBSEARCH_PROVIDER: &str = "host";

/// Convert config-layer statements into the agent evaluator form.
pub fn statements(config: &Config) -> Vec<PolicyStatement> {
    config
        .policy_statements()
        .into_iter()
        .map(|statement| {
            let effect = match statement.effect {
                PolicyEffect::Allow => StatementEffect::Allow,
                PolicyEffect::Deny => StatementEffect::Deny,
            };
            PolicyStatement::new(effect, statement.action.as_str(), statement.resource)
        })
        .collect()
}

/// Build the evaluator for one config document.
pub fn policy(config: &Config) -> StatementPolicy {
    StatementPolicy::new(statements(config))
}

/// Gate decisions for one config document's policy statements.
#[derive(Debug, Clone, Default)]
pub struct PolicyGate {
    policy: StatementPolicy,
}

impl PolicyGate {
    pub fn new(policy: StatementPolicy) -> Self {
        Self { policy }
    }

    pub fn from_config(config: &Config) -> Self {
        Self::new(policy(config))
    }

    pub fn statement_policy(&self) -> &StatementPolicy {
        &self.policy
    }

    pub fn decision(&self, action: &str, resource: &str) -> StatementEffect {
        self.policy.decision(action, resource)
    }

    pub fn allows(&self, action: &str, resource: &str) -> bool {
        self.policy.allows(action, resource)
    }

    /// `provider.use` gate for a provider id.
    pub fn provider_use(&self, provider_id: &str) -> bool {
        self.allows(ACTION_PROVIDER_USE, provider_id)
    }

    /// `tool.use` gate: returns the refusal message when denied. An allow
    /// statement never changes the later permission/approval decision.
    pub fn tool_use_denied(
        &self,
        meta: &ToolMeta,
        args: &Value,
        accesses: &[ToolAccess],
    ) -> Option<String> {
        self.policy.tool_use_denied(meta, args, accesses)
    }

    /// `integration.connect` gate for an integration id.
    pub fn integration_connect(&self, integration_id: &str) -> bool {
        self.allows(ACTION_INTEGRATION_CONNECT, integration_id)
    }

    /// `integration.use` gate for `<integration>#<account>` (or the bare id
    /// when no account backs the connection).
    pub fn integration_use(&self, integration_id: &str, account: Option<&str>) -> bool {
        self.allows(
            ACTION_INTEGRATION_USE,
            &integration_resource(integration_id, account),
        )
    }

    /// `mcp.use` gate for a server name.
    pub fn mcp_use(&self, server: &str) -> bool {
        self.allows(ACTION_MCP_USE, server)
    }

    /// `skill.use` gate for a skill name.
    pub fn skill_use(&self, skill: &str) -> bool {
        self.allows(ACTION_SKILL_USE, skill)
    }

    /// `plugin.use` gate for an installed plugin id.
    pub fn plugin_use(&self, plugin: &str) -> bool {
        self.allows(ACTION_PLUGIN_USE, plugin)
    }

    /// `websearch.use` gate for a web search provider id.
    pub fn websearch_use(&self, provider: &str) -> bool {
        self.allows(ACTION_WEBSEARCH_USE, provider)
    }
}

/// Provider id used for web-search policy checks (`host` when the port does
/// not advertise one).
pub fn web_search_provider_id(port: &dyn WebSearchPort) -> &str {
    port.provider_id()
        .filter(|id| !id.trim().is_empty())
        .unwrap_or(DEFAULT_WEBSEARCH_PROVIDER)
}

/// Whether the `WebSearch` tool should be listed/available.
pub fn web_search_available(config: &Config, port: Option<&Arc<dyn WebSearchPort>>) -> bool {
    match port {
        Some(port) => {
            PolicyGate::from_config(config).websearch_use(web_search_provider_id(port.as_ref()))
        }
        None => false,
    }
}

struct PolicyWebSearchPort {
    inner: Arc<dyn WebSearchPort>,
    gate: PolicyGate,
}

fn web_search_denied(provider: &str) -> String {
    format!("web search provider '{provider}' is denied by configuration policy")
}

#[async_trait]
impl WebSearchPort for PolicyWebSearchPort {
    fn provider_id(&self) -> Option<&str> {
        self.inner.provider_id()
    }

    async fn search(&self, request: WebSearchRequest) -> Result<WebSearchResponse, String> {
        let before = web_search_provider_id(self.inner.as_ref());
        if !self.gate.websearch_use(before) {
            return Err(web_search_denied(before));
        }
        let response = self.inner.search(request).await?;
        let reported = response.provider.trim();
        let reported = if reported.is_empty() {
            DEFAULT_WEBSEARCH_PROVIDER
        } else {
            reported
        };
        if !self.gate.websearch_use(reported) {
            return Err(web_search_denied(reported));
        }
        Ok(response)
    }
}

/// Wrap a host web-search port with the config `websearch.use` gate (checks
/// both before the call and the provider reported in the response).
pub fn web_search_port(
    config: &Config,
    port: Option<Arc<dyn WebSearchPort>>,
) -> Option<Arc<dyn WebSearchPort>> {
    let port = port?;
    Some(Arc::new(PolicyWebSearchPort {
        inner: port,
        gate: PolicyGate::from_config(config),
    }))
}

/// Filter a discovered skills list through `skill.use` statements.
pub fn filter_skills(config: &Config, skills: Vec<Skill>) -> Vec<Skill> {
    let gate = PolicyGate::from_config(config);
    skills
        .into_iter()
        .filter(|skill| gate.skill_use(&skill.name))
        .collect()
}
