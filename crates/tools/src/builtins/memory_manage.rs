//! Memory lifecycle/management tools (`memory_forget`, `memory_manage`) — spec 0022c.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::memory_port::{MemoryForgetRequest, MemoryManageRequest};
use crate::registry::Registry;

use super::memory::{SCOPES, optional_scope};
use super::memory_copy;

const STATUSES: &[&str] = &["active", "superseded", "expired", "invalidated", "all"];
const MANAGE_ACTIONS: &[&str] = &["list", "show", "consolidate", "expire"];

pub struct MemoryForgetTool {
    meta: ToolMeta,
}

impl MemoryForgetTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "memory_forget",
            memory_copy::FORGET_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "id": {"type": "string", "description": "The memory id from memory_search or memory_manage output."},
                    "reason": {"type": "string", "maxLength": 500, "description": "Optional reason kept for audit."}
                },
                "required": ["id"]
            }),
        );
        meta.destructive = true;
        meta.side_effect = SideEffect::Session;
        Self { meta }
    }
}

impl Default for MemoryForgetTool {
    fn default() -> Self {
        Self::new()
    }
}

pub struct MemoryManageTool {
    meta: ToolMeta,
}

impl MemoryManageTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "memory_manage",
            memory_copy::MANAGE_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": MANAGE_ACTIONS,
                        "description": "Management action; defaults to list."
                    },
                    "id": {"type": "string", "description": "Memory id for action 'show'."},
                    "scope": {"type": "string", "enum": SCOPES, "description": "Scope filter for action 'list'."},
                    "status": {"type": "string", "enum": STATUSES, "description": "Status filter for action 'list' (default active)."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum records to return for action 'list'."}
                }
            }),
        );
        meta.side_effect = SideEffect::Session;
        Self { meta }
    }
}

impl Default for MemoryManageTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for MemoryForgetTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(obj) = args.as_object() else {
            return ToolResult::err("memory_forget expects an object.");
        };
        let id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .unwrap_or("");
        if id.is_empty() {
            return ToolResult::err("Provide a memory id to forget.");
        }
        let reason = match obj.get("reason") {
            None | Some(Value::Null) => None,
            Some(Value::String(reason)) => {
                let trimmed = reason.trim();
                if trimmed.chars().count() > 500 {
                    return ToolResult::err("reason must be at most 500 characters.");
                }
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            }
            Some(_) => return ToolResult::err("reason must be a string."),
        };
        let Some(port) = ctx.memory_port.clone() else {
            return ToolResult::err("memory port unavailable");
        };
        let result = match port.forget(MemoryForgetRequest {
            id: id.to_string(),
            reason,
        }) {
            Ok(result) => result,
            Err(message) => return ToolResult::err(message),
        };
        match result.status.as_str() {
            "invalidated" => {
                let content = memory_copy::render_forget(&result);
                let output = json!({
                    "status": "invalidated",
                    "record": result.record,
                    "message": result.message,
                });
                let metadata = json!({"id": id, "status": "invalidated"});
                ToolResult {
                    content,
                    output: Some(output),
                    metadata: Some(metadata),
                    ..ToolResult::ok("")
                }
            }
            "not_found" => ToolResult::err(format!(
                "No memory with id {id} is visible to this session. Nothing was changed."
            )),
            "not_active" => ToolResult {
                content: result
                    .message
                    .clone()
                    .unwrap_or_else(|| format!("Memory {id} is not active. Nothing was changed.")),
                output: Some(json!({"status": "not_active", "record": result.record})),
                metadata: Some(json!({"id": id, "status": "not_active"})),
                ..ToolResult::ok("")
            },
            other => ToolResult {
                content: result
                    .message
                    .clone()
                    .unwrap_or_else(|| format!("memory forget status: {other}")),
                output: Some(json!({"status": other, "record": result.record})),
                ..ToolResult::ok("")
            },
        }
    }
}

#[async_trait]
impl Tool for MemoryManageTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(obj) = args.as_object() else {
            return ToolResult::err("memory_manage expects an object.");
        };
        let action = match obj.get("action") {
            None | Some(Value::Null) => "list".to_string(),
            Some(Value::String(action)) => action.trim().to_string(),
            Some(_) => return ToolResult::err("action must be a string."),
        };
        if action == "confirm" {
            return ToolResult::err(
                "Only the user can confirm a memory. Ask the user to run /memory confirm <id>.",
            );
        }
        if !MANAGE_ACTIONS.contains(&action.as_str()) {
            return ToolResult::err(format!(
                "Unknown action '{action}'. Use: {}.",
                MANAGE_ACTIONS.join(", ")
            ));
        }
        let id = match obj.get("id") {
            None | Some(Value::Null) => None,
            Some(Value::String(id)) if !id.trim().is_empty() => Some(id.trim().to_string()),
            Some(Value::String(_)) => None,
            Some(_) => return ToolResult::err("id must be a string."),
        };
        if action == "show" && id.is_none() {
            return ToolResult::err("Provide a memory id for action 'show'.");
        }
        let scope = match optional_scope(obj.get("scope")) {
            Ok(scope) => scope,
            Err(message) => return ToolResult::err(message),
        };
        let status = match obj.get("status") {
            None | Some(Value::Null) => None,
            Some(Value::String(status)) if STATUSES.contains(&status.as_str()) => {
                Some(status.clone())
            }
            Some(Value::String(status)) => {
                return ToolResult::err(format!(
                    "Invalid status '{status}'. Use: {}.",
                    STATUSES.join(", ")
                ));
            }
            Some(_) => return ToolResult::err("status must be a string."),
        };
        let limit = match obj.get("limit") {
            None | Some(Value::Null) => None,
            Some(value) => {
                let Some(limit) = value.as_u64() else {
                    return ToolResult::err("limit must be an integer between 1 and 100.");
                };
                if !(1..=100).contains(&limit) {
                    return ToolResult::err("limit must be an integer between 1 and 100.");
                }
                Some(limit as usize)
            }
        };
        let Some(port) = ctx.memory_port.clone() else {
            return ToolResult::err("memory port unavailable");
        };
        let result = match port.manage(MemoryManageRequest {
            action: action.clone(),
            id: id.clone(),
            scope,
            status,
            limit,
        }) {
            Ok(result) => result,
            Err(message) => return ToolResult::err(message),
        };
        let content = render_manage(&result);
        let output = json!({
            "action": result.action,
            "summary": result.summary,
            "records": result.records,
            "affected_ids": result.affected_ids,
        });
        let metadata = json!({
            "action": result.action,
            "count": result.records.len(),
            "affected": result.affected_ids.len(),
        });
        ToolResult {
            content,
            output: Some(output),
            metadata: Some(metadata),
            ..ToolResult::ok("")
        }
    }
}

fn render_manage(result: &crate::memory_port::MemoryManageResult) -> String {
    match result.action.as_str() {
        "list" => {
            let mut lines = vec![
                "memory manage status: list".to_string(),
                format!("count={}", result.records.len()),
            ];
            if result.records.is_empty() {
                lines.push("No memories matched.".into());
            } else {
                for record in &result.records {
                    lines.push(memory_copy::render_list_line(record));
                }
            }
            if !result.summary.trim().is_empty() {
                lines.push(result.summary.clone());
            }
            lines.join("\n")
        }
        "show" => {
            let Some(record) = result.records.first() else {
                return "memory manage status: show\nNo memory matched.".into();
            };
            let mut lines = vec!["memory manage status: show".to_string()];
            lines.extend(memory_copy::render_record_detail(record));
            lines.join("\n")
        }
        other => {
            let mut lines = vec![
                format!("memory manage status: {other}"),
                result.summary.clone(),
            ];
            if !result.affected_ids.is_empty() {
                lines.push(format!("ids={}", result.affected_ids.join(",")));
            }
            lines.join("\n")
        }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(MemoryForgetTool::new()));
    registry.register(std::sync::Arc::new(MemoryManageTool::new()));
}
