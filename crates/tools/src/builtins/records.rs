//! `ArtifactRecord` / `SourceRecord` — durable session records (spec 0021e).

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use async_trait::async_trait;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub const ARTIFACT_DIR: &str = "artifacts";
pub const SOURCE_DIR: &str = "sources";
pub const DEFAULT_ARTIFACT_MAX_CHARS: usize = 256 * 1024;
pub const MAX_ARTIFACT_CHARS: usize = 1024 * 1024;
pub const DEFAULT_SOURCE_EXCERPT_CHARS: usize = 24_000;
pub const MAX_SOURCE_EXCERPT_CHARS: usize = 128 * 1024;
pub const RECORD_NAME_MAX_CHARS: usize = 200;
pub const RECORD_NOTE_MAX_CHARS: usize = 1_000;
pub const SOURCE_MAX_BYTES: u64 = 5 * 1024 * 1024;
pub const DEFAULT_SOURCE_LINES: usize = 200;

pub struct ArtifactRecordTool {
    meta: ToolMeta,
}

impl ArtifactRecordTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "ArtifactRecord",
            "Record a bounded textual artifact (name, content, optional media_type/note) as a durable session record.",
            json!({
                "type": "object",
                "properties": {
                    "name": {"type": "string", "description": "Human-readable artifact name (1-200 chars)."},
                    "content": {"type": "string", "description": "Bounded textual artifact content."},
                    "media_type": {"type": "string", "description": "Optional media type such as text/markdown."},
                    "note": {"type": "string", "description": "Optional provenance note (max 1000 chars)."},
                    "max_chars": {"type": "integer", "description": "Maximum retained chars; defaults to 262144."}
                },
                "required": ["name", "content"]
            }),
        );
        meta.aliases = vec!["artifact_record".into()];
        meta.side_effect = SideEffect::Session;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(ArtifactRecordTool::new()));
    super::records_source::register(registry);
}

#[async_trait]
impl Tool for ArtifactRecordTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(name) = args.get("name").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'name'");
        };
        let Some(content) = args.get("content").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'content'");
        };
        let media_type = args.get("media_type").and_then(|v| v.as_str());
        if let Some(media) = media_type
            && !valid_media_type(media)
        {
            return ToolResult::err(format!(
                "media_type '{media}' is invalid; expected type/subtype."
            ));
        }
        let note = args.get("note").and_then(|v| v.as_str());
        let max_chars = match optional_positive(&args, "max_chars", MAX_ARTIFACT_CHARS) {
            Ok(v) => v.unwrap_or(DEFAULT_ARTIFACT_MAX_CHARS),
            Err(e) => return ToolResult::err(e),
        };
        let saved = match save_record(
            ctx, "artifact", name, content, max_chars, media_type, note, None,
        ) {
            Ok(saved) => saved,
            Err(e) => return ToolResult::err(e),
        };
        record_result(saved)
    }
}

pub(super) struct SavedRecord {
    pub(super) relative_path: String,
    pub(super) record: Value,
}

pub(super) fn record_result(saved: SavedRecord) -> ToolResult {
    let mut result = ToolResult::ok(
        serde_json::to_string_pretty(&json!({
            "path": saved.relative_path,
            "record": saved.record,
        }))
        .unwrap_or_default(),
    );
    result.note = Some(json!({"kind": "record_saved", "record": saved.record}).to_string());
    result.metadata = Some(json!({
        "path": saved.relative_path,
        "kind": saved.record.get("kind"),
        "truncated": saved.record.get("truncated"),
    }));
    result
}

pub(super) fn valid_media_type(value: &str) -> bool {
    let Some((kind, subtype)) = value.split_once('/') else {
        return false;
    };
    !kind.is_empty()
        && !subtype.is_empty()
        && kind.len() + subtype.len() < 120
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || ".+-/".contains(c))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn save_record(
    ctx: &ToolContext,
    kind: &str,
    name: &str,
    content: &str,
    max_chars: usize,
    media_type: Option<&str>,
    note: Option<&str>,
    source: Option<Value>,
) -> Result<SavedRecord, String> {
    if name.trim().is_empty() || name.chars().count() > RECORD_NAME_MAX_CHARS {
        return Err(format!(
            "Record name must be 1-{RECORD_NAME_MAX_CHARS} characters."
        ));
    }
    if let Some(note) = note
        && note.chars().count() > RECORD_NOTE_MAX_CHARS
    {
        return Err(format!(
            "Record note must be at most {RECORD_NOTE_MAX_CHARS} characters."
        ));
    }
    let kind_max = if kind == "artifact" {
        MAX_ARTIFACT_CHARS
    } else {
        MAX_SOURCE_EXCERPT_CHARS
    };
    let max_chars = max_chars.clamp(1, kind_max);
    let stored: String = content.chars().take(max_chars).collect();
    let directory = if kind == "artifact" {
        ARTIFACT_DIR
    } else {
        SOURCE_DIR
    };
    let id = next_id();
    let base = session_base(ctx);
    let dir = base.join(directory);
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let file_name = format!("{kind}-{id}.json");
    let path = dir.join(&file_name);
    let relative = format!("{directory}/{file_name}");
    let original_sha = sha256_hex(content);
    let stored_sha = sha256_hex(&stored);
    let session_id = if ctx.session_id.is_empty() {
        ctx.facts
            .get("session_id")
            .and_then(|v| v.as_str())
            .unwrap_or("session")
            .to_string()
    } else {
        ctx.session_id.clone()
    };
    let agent_id = ctx
        .facts
        .get("agent_id")
        .and_then(|v| v.as_str())
        .unwrap_or("main")
        .to_string();
    let mut record = json!({
        "id": id,
        "kind": kind,
        "name": name,
        "storedChars": stored.chars().count(),
        "originalChars": content.chars().count(),
        "truncated": stored.chars().count() < content.chars().count(),
        "originalSha256": original_sha,
        "storedSha256": stored_sha,
        "createdAt": now_ms(),
        "provenance": {
            "sessionId": session_id,
            "agentId": agent_id,
            "toolCallId": ctx.tool_call_id,
            "turnId": ctx.turn_id,
            "origin": "agent-tool",
        },
    });
    if let Some(media) = media_type {
        record["mediaType"] = json!(media);
    }
    if let Some(note) = note {
        record["note"] = json!(note);
    }
    if let Some(source) = source {
        record["source"] = source;
    }
    let file = serde_json::to_string_pretty(&json!({
        "record": record,
        "content": stored,
    }))
    .map_err(|e| format!("cannot serialize record: {e}"))?;
    let tmp = dir.join(format!(".{file_name}.tmp-{}", std::process::id()));
    std::fs::write(&tmp, format!("{file}\n")).map_err(|e| format!("cannot write record: {e}"))?;
    if let Err(e) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("cannot write record: {e}"));
    }
    Ok(SavedRecord {
        relative_path: relative,
        record,
    })
}

pub(super) fn session_base(ctx: &ToolContext) -> PathBuf {
    if let Some(dir) = ctx
        .facts
        .get("session_dir")
        .and_then(|v| v.as_str())
        .filter(|v| !v.is_empty())
    {
        return PathBuf::from(dir);
    }
    if let Some(session_id) = ctx.facts.get("session_id").and_then(|v| v.as_str())
        && !session_id.is_empty()
    {
        return std::env::temp_dir()
            .join("omnicode-records")
            .join(session_id);
    }
    if !ctx.session_id.is_empty() {
        return std::env::temp_dir()
            .join("omnicode-records")
            .join(&ctx.session_id);
    }
    ctx.cwd.join(".omnicode").join("records")
}

pub(super) fn next_id() -> String {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let now = now_ms().max(0) as u64;
    format!("{now:x}{:04x}", SEQ.fetch_add(1, Ordering::SeqCst) & 0xffff)
}

pub(super) fn sha256_hex(text: &str) -> String {
    let digest = Sha256::digest(text.as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

pub(super) fn optional_positive(
    args: &Value,
    key: &str,
    max: usize,
) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => {
            let n = value
                .as_i64()
                .ok_or_else(|| format!("{key} must be an integer."))?;
            if n <= 0 {
                return Err(format!("{key} must be a positive integer."));
            }
            if n as usize > max {
                return Err(format!("{key} must be <= {max}."));
            }
            Ok(Some(n as usize))
        }
    }
}
pub(super) fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
