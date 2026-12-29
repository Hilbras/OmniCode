//! `[policy]` statements (spec 0051b): ordered allow/deny rules controlling
//! which providers, tools, integrations, MCP servers, skills, plugins and web
//! search providers may be used. Statements are separate from provider config
//! and credentials; evaluation is last-match-wins and lives in
//! `omnicode_agent::policy_statements`.
//!
//! Layers assemble into one ordered list, lowest to highest precedence:
//! repository/project → user/global → organization → managed. Legacy
//! `enabled_providers`/`disabled_providers` migrate into `provider.use`
//! statements ahead of native `[policy]` statements.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Allow or deny effect for a policy statement.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum PolicyEffect {
    Allow,
    Deny,
}

/// Resource families controlled by policy statements.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub enum PolicyAction {
    #[serde(rename = "provider.use")]
    ProviderUse,
    #[serde(rename = "tool.use")]
    ToolUse,
    #[serde(rename = "integration.connect")]
    IntegrationConnect,
    #[serde(rename = "integration.use")]
    IntegrationUse,
    #[serde(rename = "mcp.use")]
    McpUse,
    #[serde(rename = "skill.use")]
    SkillUse,
    #[serde(rename = "plugin.use")]
    PluginUse,
    #[serde(rename = "websearch.use")]
    WebsearchUse,
}

impl PolicyAction {
    /// Every supported action in schema order.
    pub const ALL: [PolicyAction; 8] = [
        PolicyAction::ProviderUse,
        PolicyAction::ToolUse,
        PolicyAction::IntegrationConnect,
        PolicyAction::IntegrationUse,
        PolicyAction::McpUse,
        PolicyAction::SkillUse,
        PolicyAction::PluginUse,
        PolicyAction::WebsearchUse,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            PolicyAction::ProviderUse => "provider.use",
            PolicyAction::ToolUse => "tool.use",
            PolicyAction::IntegrationConnect => "integration.connect",
            PolicyAction::IntegrationUse => "integration.use",
            PolicyAction::McpUse => "mcp.use",
            PolicyAction::SkillUse => "skill.use",
            PolicyAction::PluginUse => "plugin.use",
            PolicyAction::WebsearchUse => "websearch.use",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "provider.use" => Some(PolicyAction::ProviderUse),
            "tool.use" => Some(PolicyAction::ToolUse),
            "integration.connect" => Some(PolicyAction::IntegrationConnect),
            "integration.use" => Some(PolicyAction::IntegrationUse),
            "mcp.use" => Some(PolicyAction::McpUse),
            "skill.use" => Some(PolicyAction::SkillUse),
            "plugin.use" => Some(PolicyAction::PluginUse),
            "websearch.use" => Some(PolicyAction::WebsearchUse),
            _ => None,
        }
    }
}

/// One `{effect, action, resource}` policy statement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct PolicyStatement {
    pub effect: PolicyEffect,
    pub action: PolicyAction,
    pub resource: String,
}

impl PolicyStatement {
    pub fn new(effect: PolicyEffect, action: PolicyAction, resource: impl Into<String>) -> Self {
        Self {
            effect,
            action,
            resource: resource.into(),
        }
    }

    pub fn allow(action: PolicyAction, resource: impl Into<String>) -> Self {
        Self::new(PolicyEffect::Allow, action, resource)
    }

    pub fn deny(action: PolicyAction, resource: impl Into<String>) -> Self {
        Self::new(PolicyEffect::Deny, action, resource)
    }
}

/// Top-level `[policy]` section.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PolicySection {
    /// Ordered statements; later matches win within a document.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub statements: Vec<PolicyStatement>,
}

impl PolicySection {
    pub fn is_empty(&self) -> bool {
        self.statements.is_empty()
    }

    /// Statements generated from the legacy provider allow/deny lists.
    /// `enabled = Some([])` denies every provider before the (empty) allow
    /// list; disabled entries follow, then native `[policy]` statements win
    /// ties because they are appended after these.
    pub fn legacy_provider_statements(
        enabled: Option<&[String]>,
        disabled: &[String],
    ) -> Vec<PolicyStatement> {
        let mut out = Vec::new();
        if let Some(enabled) = enabled {
            out.push(PolicyStatement::deny(PolicyAction::ProviderUse, "*"));
            for id in enabled {
                out.push(PolicyStatement::allow(
                    PolicyAction::ProviderUse,
                    id.clone(),
                ));
            }
        }
        for id in disabled {
            out.push(PolicyStatement::deny(PolicyAction::ProviderUse, id.clone()));
        }
        out
    }
}

impl crate::Config {
    /// Move legacy top-level `enabled_providers`/`disabled_providers` into
    /// ordered `provider.use` statements ahead of native `[policy]` entries.
    pub fn migrate_legacy_policy(&mut self) {
        if self.enabled_providers.is_none() && self.disabled_providers.is_none() {
            return;
        }
        let enabled = self.enabled_providers.take();
        let disabled = self.disabled_providers.take().unwrap_or_default();
        let mut statements =
            PolicySection::legacy_provider_statements(enabled.as_deref(), &disabled);
        statements.append(&mut self.policy.statements);
        self.policy.statements = statements;
    }

    /// Effective ordered statements for this document, including legacy
    /// provider lists when a caller built `Config` without migrating.
    pub fn policy_statements(&self) -> Vec<PolicyStatement> {
        let disabled = self.disabled_providers.as_deref().unwrap_or(&[]);
        let mut out =
            PolicySection::legacy_provider_statements(self.enabled_providers.as_deref(), disabled);
        out.extend(self.policy.statements.iter().cloned());
        out
    }
}
