//! Memory write tools (`memory_save`, curated `memory`) — spec 0022c.

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::memory_port::{CuratedMemoryRequest, MemorySaveRequest};
use crate::registry::Registry;

use super::memory_copy;

const SCOPES: &[&str] = &["global", "workspace", "repository", "session", "channel"];

pub struct MemorySaveTool {
    meta: ToolMeta,
}

impl MemorySaveTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "memory_save",
            memory_copy::SAVE_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "content": {"type": "string", "description": "The memory itself, as one self-contained statement."},
                    "scope": {
                        "type": "string",
                        "enum": SCOPES,
                        "description": "Where it applies: repository (default), global, workspace, session, or channel."
                    },
                    "tags": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Optional short tags for grouping and retrieval."
                    },
                    "evidence": {
                        "type": "array",
                        "items": {"type": "string"},
                        "description": "Optional file paths (relative to cwd or absolute) to cite as evidence; readable files are hashed."
                    },
                    "sensitivity": {
                        "type": "string",
                        "enum": ["normal", "secret"],
                        "description": "Sensitivity class; secret memories are never injected or sent to a provider."
                    },
                    "review": {
                        "type": "boolean",
                        "description": "Queue this memory for explicit user approval instead of storing it immediately."
                    }
                },
                "required": ["content"]
            }),
        );
        meta.side_effect = SideEffect::Session;
        Self { meta }
    }
}

impl Default for MemorySaveTool {
    fn default() -> Self {
        Self::new()
    }
}

pub struct CuratedMemoryTool {
    meta: ToolMeta,
}

impl CuratedMemoryTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "memory",
            memory_copy::CURATED_DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "target": {
                        "type": "string",
                        "enum": ["memory", "user"],
                        "description": "Which curated file to edit: 'memory' (MEMORY.md) or 'user' (USER.md)."
                    },
                    "action": {
                        "type": "string",
                        "enum": ["add", "patch", "remove"],
                        "description": "The edit to perform."
                    },
                    "content": {
                        "type": "string",
                        "description": "Required for 'add' (new entry); for 'patch' the replacement text for the matched span."
                    },
                    "new_text": {
                        "type": "string",
                        "description": "Alias for content when action is 'patch'."
                    },
                    "old_text": {
                        "type": "string",
                        "description": "Required for 'patch' and 'remove': a unique substring of the one entry to edit."
                    }
                },
                "required": ["target", "action"]
            }),
        );
        meta.side_effect = SideEffect::Session;
        meta.destructive = true;
        Self { meta }
    }
}

impl Default for CuratedMemoryTool {
    fn default() -> Self {
        Self::new()
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(MemorySaveTool::new()));
    registry.register(std::sync::Arc::new(CuratedMemoryTool::new()));
}

#[async_trait]
impl Tool for MemorySaveTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(obj) = args.as_object() else {
            return ToolResult::err("memory_save expects an object.");
        };
        if obj.contains_key("trust")
            || obj.contains_key("legal_hold")
            || obj.contains_key("legalHold")
        {
            return ToolResult::err(
                "memory_save cannot set trust or legal_hold; agent-authored memories always start unverified.",
            );
        }
        let Some(content) = obj.get("content").and_then(|v| v.as_str()) else {
            return ToolResult::err("Provide the memory content to save.");
        };
        let content = content.trim();
        if content.is_empty() {
            return ToolResult::err("Provide the memory content to save.");
        }
        let scope = match obj.get("scope") {
            None | Some(Value::Null) => None,
            Some(Value::String(scope)) if SCOPES.contains(&scope.as_str()) => Some(scope.clone()),
            Some(Value::String(scope)) => {
                return ToolResult::err(format!(
                    "Invalid scope '{scope}'. Use: {}.",
                    SCOPES.join(", ")
                ));
            }
            Some(_) => return ToolResult::err("scope must be a string."),
        };
        let tags = match string_array(obj.get("tags"), "tags") {
            Ok(tags) => tags,
            Err(message) => return ToolResult::err(message),
        };
        let evidence_paths = match string_array(obj.get("evidence"), "evidence") {
            Ok(paths) => paths,
            Err(message) => return ToolResult::err(message),
        };
        let sensitivity = match obj.get("sensitivity") {
            None | Some(Value::Null) => None,
            Some(Value::String(value)) if value == "normal" || value == "secret" => {
                Some(value.clone())
            }
            Some(Value::String(value)) => {
                return ToolResult::err(format!(
                    "Invalid sensitivity '{value}'. Use: normal, secret."
                ));
            }
            Some(_) => return ToolResult::err("sensitivity must be a string."),
        };
        let review = match obj.get("review") {
            None | Some(Value::Null) => false,
            Some(Value::Bool(value)) => *value,
            Some(_) => return ToolResult::err("review must be a boolean."),
        };
        let secret_flags = memory_copy::detect_secrets(content);
        let sensitivity = if !secret_flags.is_empty() {
            Some("secret".to_string())
        } else {
            sensitivity
        };
        let Some(port) = ctx.memory_port.clone() else {
            return ToolResult::err("memory port unavailable");
        };
        let result = match port.save(MemorySaveRequest {
            content: content.to_string(),
            scope,
            tags,
            evidence_paths,
            sensitivity,
            review,
        }) {
            Ok(result) => result,
            Err(message) => return ToolResult::err(message),
        };
        let mut message = result.message.clone();
        if !secret_flags.is_empty() {
            message = format!(
                "{} Secret-like content detected ({}): stored with sensitivity=secret.",
                message,
                secret_flags.join(", ")
            )
            .trim()
            .to_string();
        }
        let content_text = memory_copy::render_save(
            result.record.as_ref(),
            result.pending_id.as_deref(),
            &message,
        );
        let mut output = json!({
            "status": if result.queued { "queued" } else if result.record.is_some() { "stored" } else { "failed" },
            "record": result.record,
            "pending_id": result.pending_id,
            "secret_flagged": !secret_flags.is_empty(),
            "secret_types": secret_flags,
        });
        if let Some(id) = result.pending_id.as_deref() {
            output["pending"] = json!(id);
        }
        let mut metadata = json!({
            "pending": result.queued,
            "secret_flagged": !secret_flags.is_empty(),
        });
        if let Some(record) = &result.record {
            metadata["id"] = json!(record.id);
            metadata["trust"] = json!(record.trust);
            metadata["scope"] = json!(record.scope);
            metadata["sensitivity"] = json!(record.sensitivity);
        }
        if let Some(id) = &result.pending_id {
            metadata["pending_id"] = json!(id);
        }
        ToolResult {
            content: content_text,
            output: Some(output),
            metadata: Some(metadata),
            ..ToolResult::ok("")
        }
    }
}

#[async_trait]
impl Tool for CuratedMemoryTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(obj) = args.as_object() else {
            return ToolResult::err("memory expects an object.");
        };
        let target = match obj.get("target").and_then(|v| v.as_str()) {
            Some(value) if value == "memory" || value == "user" => value.to_string(),
            Some(value) => {
                return ToolResult::err(format!(
                    "Invalid memory target '{value}'. Use 'memory' or 'user'."
                ));
            }
            None => {
                return ToolResult::err(
                    "Missing required target. Retry with target='memory' or target='user'.",
                );
            }
        };
        let Some(action) = obj.get("action").and_then(|v| v.as_str()) else {
            return ToolResult::err(
                "Missing required parameter: 'action', one of add/patch/remove.",
            );
        };
        let content = obj.get("content").and_then(|v| v.as_str()).map(str::trim);
        let new_text = obj
            .get("new_text")
            .and_then(|v| v.as_str())
            .filter(|value| !value.trim().is_empty());
        let old_text = obj.get("old_text").and_then(|v| v.as_str());
        let (content, new_text) = match action {
            "add" => {
                let Some(content) = content.filter(|value| !value.is_empty()) else {
                    return ToolResult::err("Content is required for 'add' action.");
                };
                (Some(content.to_string()), None)
            }
            "patch" => {
                let Some(old) = old_text.filter(|value| !value.is_empty()) else {
                    return ToolResult::err(
                        "'patch' needs old_text — a unique substring of the entry to patch.",
                    );
                };
                let replacement = content
                    .and_then(|value| (!value.is_empty()).then(|| value.to_string()))
                    .or_else(|| new_text.map(str::to_string));
                let Some(replacement) = replacement else {
                    return ToolResult::err(
                        "content (the new text for the old_text span) is required for 'patch' action. Use remove to delete an entry.",
                    );
                };
                let _ = old;
                (Some(replacement), None)
            }
            "remove" => {
                if old_text.is_none_or(|value| value.is_empty()) {
                    return ToolResult::err(
                        "'remove' needs old_text — a unique substring of the entry to remove.",
                    );
                }
                (None, None)
            }
            "replace" => {
                return ToolResult::err(
                    "'replace' is not available; use 'patch': old_text is the exact span to change and content is its replacement.",
                );
            }
            other => {
                return ToolResult::err(format!(
                    "Unknown action '{other}'. Use: add, patch, remove."
                ));
            }
        };
        let Some(port) = ctx.memory_port.clone() else {
            return ToolResult::err("memory port unavailable");
        };
        let result = match port.curated(CuratedMemoryRequest {
            target: target.clone(),
            action: action.to_string(),
            content,
            old_text: old_text.map(str::to_string),
            new_text,
        }) {
            Ok(result) => result,
            Err(message) => return ToolResult::err(message),
        };
        let content_text = memory_copy::render_curated(&result);
        let output = json!({
            "success": true,
            "target": result.target,
            "action": result.action,
            "changed": result.changed,
            "message": result.message,
            "usage": result.usage,
            "entry_count": result.entry_count,
            "entries": result.entries,
            "rendered": result.rendered_block,
        });
        let metadata = json!({
            "target": result.target,
            "action": result.action,
            "entry_count": result.entry_count,
            "changed": result.changed,
        });
        ToolResult {
            content: content_text,
            output: Some(output),
            metadata: Some(metadata),
            ..ToolResult::ok("")
        }
    }
}

fn string_array(value: Option<&Value>, field: &str) -> Result<Vec<String>, String> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    let Some(items) = value.as_array() else {
        return Err(format!("{field} must be an array of strings."));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let Some(text) = item.as_str() else {
            return Err(format!("{field} must be an array of strings."));
        };
        out.push(text.to_string());
    }
    Ok(out)
}
