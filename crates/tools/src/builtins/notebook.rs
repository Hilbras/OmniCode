//! `NotebookEdit` — read and edit Jupyter `.ipynb` cells while preserving the
//! rest of the notebook JSON (spec 0021e).

use async_trait::async_trait;
use serde_json::{Value, json};

use super::notebook_doc::{atomic_write, edit_document, parse_notebook, summarize};
use crate::contract::{
    FileOp, SideEffect, Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta, ToolResult,
};
use crate::registry::Registry;

pub const NOTEBOOK_MAX_BYTES: usize = 5 * 1024 * 1024;
pub const NOTEBOOK_MAX_CELLS: usize = 5_000;
pub const NOTEBOOK_MAX_SOURCE_CHARS: usize = 200_000;
pub const NOTEBOOK_READ_MAX_CHARS: usize = 30_000;

pub struct NotebookEditTool {
    meta: ToolMeta,
}

impl NotebookEditTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "NotebookEdit",
            "Read or edit Jupyter .ipynb notebooks. Supports read, insert, replace, and delete of cells with JSON schema validation and atomic writes.",
            json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["read", "insert", "replace", "delete"],
                        "description": "Notebook operation."
                    },
                    "path": {"type": "string", "description": "Path to an .ipynb notebook."},
                    "index": {"type": "integer", "description": "Zero-based cell index."},
                    "cell_id": {"type": "string", "description": "Cell id alternative to index for replace/delete."},
                    "cell_type": {
                        "type": "string",
                        "enum": ["code", "markdown", "raw"],
                        "description": "Cell type for insert or replace."
                    },
                    "source": {"type": "string", "description": "Cell source for insert or replace."}
                },
                "required": ["action", "path"]
            }),
        );
        meta.aliases = vec!["notebook_edit".into()];
        meta.side_effect = SideEffect::Workspace;
        meta.destructive = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(NotebookEditTool::new()));
}

#[async_trait]
impl Tool for NotebookEditTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        let Some(path) = args.get("path").and_then(|v| v.as_str()) else {
            return Vec::new();
        };
        let read_only = args.get("action").and_then(|v| v.as_str()) == Some("read");
        vec![ToolAccess::File {
            op: if read_only {
                FileOp::Read
            } else {
                FileOp::Write
            },
            path: path.to_string(),
            recursive: false,
        }]
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(action) = args.get("action").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'action'");
        };
        if !matches!(action, "read" | "insert" | "replace" | "delete") {
            return ToolResult::err(format!(
                "action must be one of read, insert, replace, delete; got '{action}'"
            ));
        }
        let Some(raw) = args.get("path").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'path'");
        };
        let path = match ctx.guard_path(raw) {
            Ok(path) => path,
            Err(e) => return ToolResult::err(e),
        };
        if ctx.path_policy.is_none()
            && let Some(refusal) = crate::sensitive::sensitive_refusal(raw, &path)
        {
            return ToolResult::err(refusal);
        }
        let meta = match std::fs::metadata(&path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return ToolResult::err(format!("\"{raw}\" does not exist."));
            }
            Err(e) => return ToolResult::err(format!("cannot read {raw}: {e}")),
        };
        if !meta.is_file() {
            return ToolResult::err(format!("{raw} is not a file."));
        }
        if meta.len() as usize > NOTEBOOK_MAX_BYTES {
            return ToolResult::err(format!(
                "Notebook is {} bytes; limit is {NOTEBOOK_MAX_BYTES}.",
                meta.len()
            ));
        }
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(e) => return ToolResult::err(format!("cannot read {raw}: {e}")),
        };
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text,
            Err(_) => return ToolResult::err(format!("{raw} is not valid UTF-8 JSON.")),
        };
        let mut document = match parse_notebook(text) {
            Ok(doc) => doc,
            Err(e) => return ToolResult::err(e),
        };
        if action == "read" {
            return ToolResult::ok(summarize(&document));
        }
        let message = match edit_document(&mut document, action, &args) {
            Ok(message) => message,
            Err(e) => return ToolResult::err(e),
        };
        let serialized = match serde_json::to_string_pretty(&document) {
            Ok(json) => format!("{json}\n"),
            Err(e) => return ToolResult::err(format!("cannot serialize notebook: {e}")),
        };
        if serialized.len() > NOTEBOOK_MAX_BYTES {
            return ToolResult::err(format!(
                "Notebook is {} bytes; limit is {NOTEBOOK_MAX_BYTES}.",
                serialized.len()
            ));
        }
        if let Err(e) = atomic_write(&path, &serialized) {
            return ToolResult::err(format!("cannot write {raw}: {e}"));
        }
        ctx.file_cache.record(&path);
        ToolResult::ok(message)
    }
}
