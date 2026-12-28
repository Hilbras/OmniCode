//! `Skill` — load a skill's instructions by name from the catalog.

use std::sync::Arc;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub struct SkillTool {
    meta: ToolMeta,
    catalog: Arc<omnicode_skills::Catalog>,
}

impl SkillTool {
    pub fn new(catalog: Arc<omnicode_skills::Catalog>) -> Self {
        let mut meta = ToolMeta::new(
            "Skill",
            "Load the instructions for a named skill from the skills catalog and follow them.",
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Exact skill name from the catalog"},
                    "args": {"type": "string", "description": "Optional arguments"}
                },
                "required": ["name"]
            }),
        );
        meta.aliases = vec!["skill".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        Self { meta, catalog }
    }
}

pub fn register(registry: &mut Registry, catalog: Arc<omnicode_skills::Catalog>) {
    registry.register(std::sync::Arc::new(SkillTool::new(catalog)));
}

#[async_trait]
impl Tool for SkillTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, _ctx: &ToolContext) -> ToolResult {
        let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'name'");
        };
        let skill_args = args.get("args").and_then(|v| v.as_str()).unwrap_or("");
        match self.catalog.try_activate(name, skill_args, "model-tool") {
            Ok(act) => {
                let mut res = ToolResult::ok(act.block);
                res.note = Some(act.record.to_string());
                res
            }
            Err(omnicode_skills::ActivateError::ModelInvocationDisabled(skill)) => {
                ToolResult::err(format!(
                    "Skill \"{skill}\" can only be triggered by the user (model invocation is disabled)."
                ))
            }
            Err(omnicode_skills::ActivateError::NotFound(skill)) => {
                ToolResult::err(format!("unknown skill '{skill}'"))
            }
        }
    }
}
