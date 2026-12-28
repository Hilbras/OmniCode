//! `SelectTools` — activate deferred tools so they become callable.
//! The active set is tracked in the context facts (per-session in M1).

use std::sync::Mutex;

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

static ACTIVE: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub struct SelectToolsTool {
    meta: ToolMeta,
}

impl SelectToolsTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "SelectTools",
            "Activate deferred or MCP tools by name so they can be called and appear in the tool list.",
            json!({
                "type": "object",
                "properties": { "tools": {"type": "array", "items": {"type": "string"}} },
                "required": ["tools"]
            }),
        );
        meta.aliases = vec!["select_tools".into(), "tool_search".into()];
        meta.concurrent_safe = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(SelectToolsTool::new()));
}

/// Names currently activated via SelectTools.
#[allow(dead_code)]
pub fn active_tools() -> Vec<String> {
    ACTIVE.lock().map(|g| g.clone()).unwrap_or_default()
}

#[async_trait]
impl Tool for SelectToolsTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, _ctx: &ToolContext) -> ToolResult {
        let names: Vec<String> = args
            .get("tools")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        if names.is_empty() {
            return ToolResult::err("missing 'tools'");
        }
        if let Ok(mut guard) = ACTIVE.lock() {
            for n in &names {
                if !guard.contains(n) {
                    guard.push(n.clone());
                }
            }
        }
        ToolResult::ok(format!("activated: {}", names.join(", ")))
    }
}
