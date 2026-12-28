//! `RequestPermissions` — structured permission-rule request (spec 0021e).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolAccesses, ToolContext, ToolMeta, ToolResult};
use crate::ports::PermissionRuleRequest;
use crate::registry::Registry;

pub const DESCRIPTION: &str = "Request additional permission rules for this session. Each rule is intersected with the \
active profile allowlist and refused if it would weaken an existing deny. Rules with project or user scope are out of \
band and cannot be set here.";

pub struct RequestPermissionsTool {
    meta: ToolMeta,
}

impl RequestPermissionsTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "RequestPermissions",
            DESCRIPTION,
            json!({
                "type": "object",
                "properties": {
                    "rules": {
                        "type": "array",
                        "description": "One or more permission rules to request.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "decision": {"type": "string", "enum": ["allow", "deny", "ask"]},
                                "scope": {"type": "string", "enum": ["turn-override", "session-runtime"]},
                                "pattern": {"type": "string", "description": "Tool name or tool(args) pattern."},
                                "reason": {"type": "string"}
                            },
                            "required": ["decision", "scope", "pattern"]
                        }
                    }
                },
                "required": ["rules"]
            }),
        );
        meta.aliases = vec!["request_permissions".into()];
        meta.side_effect = SideEffect::External;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(RequestPermissionsTool::new()));
}

fn parse_rules(args: &Value) -> Result<Vec<PermissionRuleRequest>, String> {
    let Some(rules) = args.get("rules").and_then(|v| v.as_array()) else {
        return Err("rules must be a non-empty array.".to_string());
    };
    if rules.is_empty() {
        return Err("rules must contain at least one rule.".to_string());
    }
    let mut out = Vec::with_capacity(rules.len());
    for (idx, rule) in rules.iter().enumerate() {
        let Some(obj) = rule.as_object() else {
            return Err(format!("rules[{idx}] must be an object."));
        };
        let decision = obj
            .get("decision")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("rules[{idx}].decision is required."))?;
        if !matches!(decision, "allow" | "deny" | "ask") {
            return Err(format!(
                "rules[{idx}].decision must be one of allow, deny, ask."
            ));
        }
        let scope = obj
            .get("scope")
            .and_then(|v| v.as_str())
            .ok_or_else(|| format!("rules[{idx}].scope is required."))?;
        if !matches!(scope, "turn-override" | "session-runtime") {
            return Err(format!(
                "rules[{idx}].scope must be one of turn-override, session-runtime."
            ));
        }
        let pattern = obj
            .get("pattern")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .ok_or_else(|| format!("rules[{idx}].pattern must not be empty."))?;
        let reason = obj
            .get("reason")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        out.push(PermissionRuleRequest {
            decision: decision.to_string(),
            scope: scope.to_string(),
            pattern: pattern.to_string(),
            reason,
        });
    }
    Ok(out)
}

#[async_trait]
impl Tool for RequestPermissionsTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, _args: &Value) -> ToolAccesses {
        Vec::new()
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let rules = match parse_rules(&args) {
            Ok(rules) => rules,
            Err(e) => return ToolResult::err(e),
        };
        let Some(port) = &ctx.permission_port else {
            return ToolResult::err("permission port unavailable");
        };
        let grant = match port.request(rules) {
            Ok(grant) => grant,
            Err(e) => return ToolResult::err(format!("permission request failed: {e}")),
        };
        let mut lines = Vec::new();
        if !grant.granted.is_empty() {
            lines.push(format!("Granted: {}", grant.granted.join(", ")));
        }
        for refused in &grant.refused {
            lines.push(format!("Refused {refused}"));
        }
        let output = if lines.is_empty() {
            "No permission rules were granted.".to_string()
        } else {
            lines.join("\n")
        };
        let mut result = if grant.granted.is_empty() {
            ToolResult::err(output)
        } else {
            ToolResult::ok(output)
        };
        result.metadata = Some(json!({
            "granted": grant.granted,
            "refused_count": grant.refused.len(),
        }));
        result
    }
}
