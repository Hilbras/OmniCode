//! Active-skill tool grants (old `SkillToolEnforcer`): while a skill that
//! declares `allowed-tools` / `disallowed-tools` is active, the model is only
//! offered the permitted tools and calls outside the grant are refused rather
//! than silently executed.

use omnicode_providers::ToolSpec;
use omnicode_tools::Disclosure;
use omnicode_tools::registry::Registry;
use serde_json::Value;

/// Tool restriction armed by the most recent `skill_activated` record.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SkillGrant {
    pub skill: String,
    pub allowed: Vec<String>,
    pub disallowed: Vec<String>,
}

impl SkillGrant {
    /// Whether the grant restricts anything at all.
    pub fn is_active(&self) -> bool {
        !self.allowed.is_empty() || !self.disallowed.is_empty()
    }

    /// Whether `tool` may be shown/called under this grant.
    pub fn allows(&self, tool: &str) -> bool {
        if !self.is_active() {
            return true;
        }
        if self.disallowed.iter().any(|p| pattern_matches(p, tool)) {
            return false;
        }
        self.allowed.is_empty() || self.allowed.iter().any(|p| pattern_matches(p, tool))
    }

    /// Build a grant from a `skill_activated` event payload / activation record.
    pub fn from_activation(record: &Value) -> Option<Self> {
        let skill = record
            .get("skill_name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let list = |key: &str| -> Vec<String> {
            record
                .get(key)
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let allowed = list("allowed_tools");
        let disallowed = list("disallowed_tools");
        if allowed.is_empty() && disallowed.is_empty() {
            return None;
        }
        Some(Self {
            skill,
            allowed,
            disallowed,
        })
    }

    /// Denial fed back to the model when it calls a tool the skill forbids
    /// (old `enforceTool` copy).
    pub fn deny_message(&self, tool: &str) -> String {
        let name = if self.skill.is_empty() {
            "the active skill"
        } else {
            self.skill.as_str()
        };
        format!(
            "Skill \"{name}\" does not permit the {tool} tool. Do not try another tool to \
             reach the same effect; finish the skill using only the tools it allows, or tell \
             the user what is blocked."
        )
    }
}

/// Wildcard tool pattern match (old `matchesTool`): `*`, `prefix*` or exact.
pub fn pattern_matches(pattern: &str, tool: &str) -> bool {
    if pattern == "*" {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix('*') {
        return tool.starts_with(prefix);
    }
    pattern == tool
}

/// Tool specs exposed to the model for this step: inline tools, deferred tools
/// once `SelectTools` activated them, all narrowed by the active skill grant.
pub fn visible_tool_specs(
    registry: &Registry,
    grant: Option<&SkillGrant>,
    active_deferred: &[String],
    allowed_tools: Option<&[String]>,
) -> Vec<ToolSpec> {
    let specs: Vec<ToolSpec> = registry
        .list()
        .iter()
        .filter(|e| match e.meta.disclosure {
            Disclosure::Inline => true,
            Disclosure::Deferred => active_deferred.iter().any(|n| n == &e.meta.name),
        })
        .filter(|e| grant.is_none_or(|g| g.allows(&e.meta.name)))
        .filter(|e| allowed_tools.is_none_or(|list| list.iter().any(|n| n == &e.meta.name)))
        .map(|e| ToolSpec {
            name: e.meta.name.clone(),
            description: e.meta.description.clone(),
            parameters: e.meta.parameters.clone(),
        })
        .collect();
    omnicode_providers::canonical_tool_specs(&specs)
}

/// Whether a deferred tool may be called right now.
pub fn deferred_ready(name: &str, disposal: Disclosure, active_deferred: &[String]) -> bool {
    disposal != Disclosure::Deferred || active_deferred.iter().any(|n| n == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn grant_patterns_and_messages() {
        let grant = SkillGrant {
            skill: "review".into(),
            allowed: vec!["Read".into(), "Grep*".into()],
            disallowed: vec!["Bash".into()],
        };
        assert!(grant.allows("Read"));
        assert!(grant.allows("GrepTool"));
        assert!(!grant.allows("Bash"));
        assert!(!grant.allows("Write"));
        assert!(
            grant
                .deny_message("Bash")
                .contains("does not permit the Bash tool")
        );
        assert!(SkillGrant::default().allows("anything"));
        assert!(pattern_matches("*", "x"));
        assert!(pattern_matches("mcp__*", "mcp__a__b"));
    }

    #[test]
    fn grant_parses_activation_record() {
        let rec = json!({
            "kind": "skill_activated",
            "skill_name": "demo",
            "allowed_tools": ["Read"],
            "disallowed_tools": []
        });
        let g = SkillGrant::from_activation(&rec).unwrap();
        assert_eq!(g.skill, "demo");
        assert!(g.allows("Read"));
        assert!(!g.allows("Bash"));
        // Unrestricted skills arm nothing.
        let open = json!({"kind": "skill_activated", "skill_name": "open"});
        assert!(SkillGrant::from_activation(&open).is_none());
    }
}
