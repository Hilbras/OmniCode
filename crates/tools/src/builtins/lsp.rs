//! `Lsp` — query language servers for diagnostics, hover, definition,
//! references and document/workspace symbols (spec 0021g).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{
    LspOperation, LspRequest, SideEffect, Tool, ToolAccess, ToolAccesses, ToolContext, ToolMeta,
    ToolResult,
};
use crate::registry::Registry;

pub const DESCRIPTION: &str = "Query a language server for code intelligence: diagnostics, hover, \
definition, references, document_symbols, or workspace_symbols. `line` and `character` are 1-based \
(source positions are passed to the server as 0-based LSP coordinates); hover, definition and \
references require both. File operations resolve the language server from the project files \
(Cargo.toml → rust-analyzer, tsconfig.json/package.json → typescript-language-server, \
pyproject.toml/requirements.txt → pyright-langserver); overrides live in .omnicode/lsp.toml. \
workspace_symbols accepts an optional `path` to pick the server/root and a `query`; other \
operations require `path`. Returns a typed unavailable error when no server matches the file or \
the configured command is not installed, and bounds every operation with timeout_ms.";

pub const MIN_TIMEOUT_MS: u64 = 100;
pub const MAX_TIMEOUT_MS: u64 = 60_000;
pub const MAX_OUTPUT_BYTES: usize = 256 * 1024;
pub const LSP_PORT_UNAVAILABLE: &str = "lsp port unavailable";
pub const LSP_CANCELLED: &str = "LSP request cancelled.";
const OPERATIONS: &str =
    "diagnostics, hover, definition, references, document_symbols, workspace_symbols";

pub struct LspTool {
    meta: ToolMeta,
}

impl LspTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "Lsp",
            DESCRIPTION,
            json!({
                "type": "object",
                "properties": {
                    "operation": {
                        "type": "string",
                        "enum": ["diagnostics", "hover", "definition", "references", "document_symbols", "workspace_symbols"],
                        "description": "Code-intelligence operation to run."
                    },
                    "path": {
                        "type": "string",
                        "description": "File path (relative to cwd or absolute). Required for every operation except workspace_symbols; optional there to select the server/root."
                    },
                    "line": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "1-based line for hover, definition and references."
                    },
                    "character": {
                        "type": "integer",
                        "minimum": 1,
                        "description": "1-based character/column for hover, definition and references."
                    },
                    "query": {
                        "type": "string",
                        "description": "workspace_symbols query; omit or empty for all symbols."
                    },
                    "timeout_ms": {
                        "type": "integer",
                        "minimum": 100,
                        "maximum": 60000,
                        "description": "Operation timeout in milliseconds (default: server request timeout)."
                    }
                },
                "required": ["operation"]
            }),
        );
        meta.aliases = vec!["lsp".into(), "code_intelligence".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::None;
        meta.max_output_bytes = Some(MAX_OUTPUT_BYTES);
        Self { meta }
    }
}

impl Default for LspTool {
    fn default() -> Self {
        Self::new()
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(LspTool::new()));
}

fn parse_operation(raw: &str) -> Option<LspOperation> {
    match raw.trim() {
        "diagnostics" => Some(LspOperation::Diagnostics),
        "hover" => Some(LspOperation::Hover),
        "definition" => Some(LspOperation::Definition),
        "references" => Some(LspOperation::References),
        "document_symbols" => Some(LspOperation::DocumentSymbols),
        "workspace_symbols" => Some(LspOperation::WorkspaceSymbols),
        _ => None,
    }
}

fn parse_position(args: &Value, operation: LspOperation) -> Result<Option<(u32, u32)>, String> {
    if !matches!(
        operation,
        LspOperation::Hover | LspOperation::Definition | LspOperation::References
    ) {
        return Ok(None);
    }
    let name = operation.as_str();
    let line = parse_positive_u32(args.get("line"), "line")?
        .ok_or_else(|| format!("line is required for {name}."))?;
    let character = parse_positive_u32(args.get("character"), "character")?
        .ok_or_else(|| format!("character is required for {name}."))?;
    Ok(Some((line - 1, character - 1)))
}

fn parse_positive_u32(value: Option<&Value>, name: &str) -> Result<Option<u32>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(number) = value.as_i64() else {
        return Err(format!("{name} must be a positive integer."));
    };
    if number < 1 || number > i64::from(u32::MAX) {
        return Err(format!(
            "{name} must be a positive integer between 1 and {}.",
            u32::MAX
        ));
    }
    Ok(Some(number as u32))
}

fn parse_timeout(args: &Value) -> Result<Option<u64>, String> {
    let Some(value) = args.get("timeout_ms") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(number) = value.as_u64() else {
        return Err(format!(
            "timeout_ms must be an integer between {MIN_TIMEOUT_MS} and {MAX_TIMEOUT_MS}."
        ));
    };
    if !(MIN_TIMEOUT_MS..=MAX_TIMEOUT_MS).contains(&number) {
        return Err(format!(
            "timeout_ms must be an integer between {MIN_TIMEOUT_MS} and {MAX_TIMEOUT_MS}."
        ));
    }
    Ok(Some(number))
}

fn parse_query(args: &Value) -> Result<Option<String>, String> {
    let Some(value) = args.get("query") else {
        return Ok(Some(String::new()));
    };
    if value.is_null() {
        return Ok(Some(String::new()));
    }
    let Some(text) = value.as_str() else {
        return Err("query must be a string.".into());
    };
    Ok(Some(text.trim().to_string()))
}

#[async_trait]
impl Tool for LspTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn accesses(&self, args: &Value) -> ToolAccesses {
        args.get("path")
            .and_then(Value::as_str)
            .map(|path| vec![ToolAccess::read(path)])
            .unwrap_or_default()
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(raw_operation) = args.get("operation").and_then(Value::as_str) else {
            return ToolResult::err(format!(
                "operation is required; expected one of {OPERATIONS}."
            ));
        };
        let Some(operation) = parse_operation(raw_operation) else {
            return ToolResult::err(format!(
                "operation must be one of {OPERATIONS}; got '{raw_operation}'."
            ));
        };
        let needs_path = operation != LspOperation::WorkspaceSymbols;
        let raw_path = args
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|path| !path.is_empty());
        let resolved_path = match raw_path {
            Some(raw) => {
                let path = match ctx.guard_path(raw) {
                    Ok(path) => path,
                    Err(error) => return ToolResult::err(error),
                };
                if ctx.path_policy.is_none()
                    && let Some(refusal) = crate::sensitive::sensitive_refusal(raw, &path)
                {
                    return ToolResult::err(refusal);
                }
                match std::fs::metadata(&path) {
                    Ok(meta) if meta.is_file() => {}
                    Ok(_) => return ToolResult::err(format!("\"{raw}\" is not a file.")),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                        return ToolResult::err(format!("\"{raw}\" does not exist."));
                    }
                    Err(error) => {
                        return ToolResult::err(format!("cannot read {raw}: {error}"));
                    }
                }
                Some(path)
            }
            None if needs_path => {
                return ToolResult::err(format!("path is required for {}.", operation.as_str()));
            }
            None => None,
        };
        let position = match parse_position(&args, operation) {
            Ok(position) => position,
            Err(message) => return ToolResult::err(message),
        };
        let query = if operation == LspOperation::WorkspaceSymbols {
            match parse_query(&args) {
                Ok(query) => query,
                Err(message) => return ToolResult::err(message),
            }
        } else {
            None
        };
        let timeout_ms = match parse_timeout(&args) {
            Ok(timeout) => timeout,
            Err(message) => return ToolResult::err(message),
        };
        let Some(port) = ctx.lsp_port.clone() else {
            return ToolResult::err(LSP_PORT_UNAVAILABLE);
        };
        let request = LspRequest {
            operation,
            path: resolved_path.map(|path| path.display().to_string()),
            line: position.map(|(line, _)| line),
            character: position.map(|(_, character)| character),
            query,
            timeout_ms,
        };
        let cancelled = ctx.cancel.notified();
        tokio::pin!(cancelled);
        let result = tokio::select! {
            biased;
            _ = &mut cancelled => return ToolResult::err(LSP_CANCELLED),
            result = port.request(request) => result,
        };
        match result {
            Ok(response) => {
                let metadata = json!({
                    "operation": operation.as_str(),
                    "server": response.server,
                    "language": response.language,
                    "count": response.count,
                    "truncated": response.truncated,
                });
                ToolResult::ok(response.text).with_metadata(metadata)
            }
            Err(message) => ToolResult::err(message),
        }
    }
}
