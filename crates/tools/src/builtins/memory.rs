//! Memory read/search tool (`memory_search`) and registration — spec 0022c.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use crate::memory_port::MemorySearchRequest;
use crate::registry::Registry;

use super::memory_copy;
use super::{memory_manage, memory_write};

pub(super) const SCOPES: &[&str] = &["global", "workspace", "repository", "session", "channel"];

pub struct MemorySearchTool {
    meta: ToolMeta,
}

impl MemorySearchTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "memory_search",
            memory_copy::SEARCH_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "query": {"type": "string", "description": "What to look for, in natural language."},
                    "scope": {
                        "type": "string",
                        "enum": SCOPES,
                        "description": "Restrict results to this scope tier. Defaults to every scope visible to this session."
                    },
                    "include_untrusted": {
                        "type": "boolean",
                        "description": "Include unverified memories (labeled). Defaults to true for explicit search."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 25,
                        "description": "Maximum number of memories to return."
                    }
                },
                "required": ["query"]
            }),
        );
        meta.read_only = true;
        meta.concurrent_safe = true;
        Self { meta }
    }
}

impl Default for MemorySearchTool {
    fn default() -> Self {
        Self::new()
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(MemorySearchTool::new()));
    memory_manage::register(registry);
    memory_write::register(registry);
}

#[async_trait]
impl Tool for MemorySearchTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(obj) = args.as_object() else {
            return ToolResult::err("memory_search expects an object.");
        };
        let query = obj
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        if query.is_empty() {
            return ToolResult::err("Provide a non-empty query.");
        }
        let scope = match optional_scope(obj.get("scope")) {
            Ok(scope) => scope,
            Err(message) => return ToolResult::err(message),
        };
        let include_untrusted = match obj.get("include_untrusted") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(value)) => *value,
            Some(_) => return ToolResult::err("include_untrusted must be a boolean."),
        };
        let limit = match obj.get("limit") {
            None | Some(Value::Null) => None,
            Some(value) => {
                let Some(limit) = value.as_u64() else {
                    return ToolResult::err("limit must be an integer between 1 and 25.");
                };
                if !(1..=25).contains(&limit) {
                    return ToolResult::err("limit must be an integer between 1 and 25.");
                }
                Some(limit as usize)
            }
        };
        let Some(port) = ctx.memory_port.clone() else {
            return ToolResult::err("memory port unavailable");
        };
        let result = match port.search(MemorySearchRequest {
            query: query.to_string(),
            scope,
            include_untrusted,
            limit,
        }) {
            Ok(result) => result,
            Err(message) => return ToolResult::err(message),
        };
        let status = if result.complete && result.hits.is_empty() {
            "no_match"
        } else if result.complete {
            "complete"
        } else {
            "partial"
        };
        let content =
            memory_copy::render_search(&result.hits, result.complete, result.reason.as_deref());
        let output = json!({
            "status": status,
            "results": result.hits,
            "complete": result.complete,
            "reason": result.reason,
        });
        let metadata = json!({
            "memory_count": result.hits.len(),
            "complete": result.complete,
        });
        ToolResult {
            content,
            output: Some(output),
            metadata: Some(metadata),
            ..ToolResult::ok("")
        }
    }
}

pub(super) fn optional_scope(value: Option<&Value>) -> Result<Option<String>, String> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(scope)) if SCOPES.contains(&scope.as_str()) => Ok(Some(scope.clone())),
        Some(Value::String(scope)) => Err(format!(
            "Invalid scope '{scope}'. Use: {}.",
            SCOPES.join(", ")
        )),
        Some(_) => Err("scope must be a string.".into()),
    }
}
