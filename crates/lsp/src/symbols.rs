//! Document and workspace symbol formatting for LSP responses.

use std::path::Path;

use serde_json::Value;

use crate::format::{Rendered, display_path, display_uri, one_line, range_start};
use crate::servers::MAX_RESULTS;

pub fn symbol_kind_name(kind: Option<&Value>) -> String {
    let name = match kind.and_then(Value::as_u64) {
        Some(1) => "file",
        Some(2) => "module",
        Some(3) => "namespace",
        Some(4) => "package",
        Some(5) => "class",
        Some(6) => "method",
        Some(7) => "property",
        Some(8) => "field",
        Some(9) => "constructor",
        Some(10) => "enum",
        Some(11) => "interface",
        Some(12) => "function",
        Some(13) => "variable",
        Some(14) => "constant",
        Some(15) => "string",
        Some(16) => "number",
        Some(17) => "boolean",
        Some(18) => "array",
        Some(19) => "object",
        Some(20) => "key",
        Some(21) => "null",
        Some(22) => "enum_member",
        Some(23) => "struct",
        Some(24) => "event",
        Some(25) => "operator",
        Some(26) => "type_parameter",
        Some(other) => return format!("kind_{other}"),
        None => "unknown",
    };
    name.to_string()
}

fn collect_document_symbol(
    value: &Value,
    workspace: &Path,
    depth: usize,
    lines: &mut Vec<String>,
    count: &mut usize,
) {
    let Some(object) = value.as_object() else {
        return;
    };
    let name = object
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("(unnamed)");
    let kind = symbol_kind_name(object.get("kind"));
    let detail = object.get("detail").and_then(Value::as_str);
    let (uri, line, column) = if let Some(location) = object.get("location") {
        let uri = location.get("uri").and_then(Value::as_str).unwrap_or("");
        let (line, character) = range_start(location.get("range"));
        (display_uri(uri, workspace), line + 1, character + 1)
    } else {
        let range = object.get("selectionRange").or_else(|| object.get("range"));
        let (line, character) = range_start(range);
        (String::new(), line + 1, character + 1)
    };
    if *count < MAX_RESULTS {
        let mut rendered = format!("  {}{} [{}]", "  ".repeat(depth), name, kind);
        if !uri.is_empty() {
            rendered.push_str(&format!(" {uri}"));
        }
        rendered.push_str(&format!(" {line}:{column}"));
        if let Some(detail) = detail.map(str::trim).filter(|d| !d.is_empty()) {
            rendered.push_str(&format!(" - {}", one_line(detail)));
        }
        lines.push(rendered);
    }
    *count += 1;
    if let Some(children) = object.get("children").and_then(Value::as_array) {
        for child in children {
            collect_document_symbol(child, workspace, depth + 1, lines, count);
        }
    }
}

/// Format a `textDocument/documentSymbol` response (hierarchical or flat).
pub fn render_document_symbols(path: &Path, workspace: &Path, value: &Value) -> Rendered {
    let display = display_path(path, workspace);
    let items = value.as_array().cloned().unwrap_or_default();
    let mut lines = Vec::new();
    let mut count = 0usize;
    for item in &items {
        collect_document_symbol(item, workspace, 0, &mut lines, &mut count);
    }
    if count == 0 {
        return Rendered {
            text: format!("No document symbols found for {display}."),
            count: 0,
            truncated: false,
        };
    }
    let truncated = count > MAX_RESULTS;
    let mut out = vec![format!("Document symbols for {display} ({count}):")];
    out.extend(lines);
    if truncated {
        out.push(format!("  … and {} more (truncated)", count - MAX_RESULTS));
    }
    Rendered {
        text: out.join("\n"),
        count,
        truncated,
    }
}

/// Format a `workspace/symbol` response.
pub fn render_workspace_symbols(query: &str, workspace: &Path, value: &Value) -> Rendered {
    let items = value.as_array().cloned().unwrap_or_default();
    if items.is_empty() {
        let text = if query.is_empty() {
            "No workspace symbols found.".to_string()
        } else {
            format!("No workspace symbols found for query \"{query}\".")
        };
        return Rendered {
            text,
            count: 0,
            truncated: false,
        };
    }
    let total = items.len();
    let truncated = total > MAX_RESULTS;
    let mut lines = vec![if query.is_empty() {
        format!("Workspace symbols ({total}):")
    } else {
        format!("Workspace symbols for \"{query}\" ({total}):")
    }];
    for item in items.iter().take(MAX_RESULTS) {
        let name = item
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("(unnamed)");
        let kind = symbol_kind_name(item.get("kind"));
        let location = item.get("location").unwrap_or(&Value::Null);
        let (uri, line, column) = if let Some(path) = item.get("location").and_then(Value::as_str) {
            (path.to_string(), 1, 1)
        } else {
            let uri = location.get("uri").and_then(Value::as_str).unwrap_or("");
            let (line, character) = range_start(location.get("range"));
            (uri.to_string(), line + 1, character + 1)
        };
        let path = if uri.is_empty() {
            "(unknown)".to_string()
        } else {
            display_uri(&uri, workspace)
        };
        let mut text = format!("  {name} [{kind}] {path}:{line}:{column}");
        if let Some(container) = item
            .get("containerName")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|container| !container.is_empty())
        {
            text.push_str(&format!(" (in {container})"));
        }
        lines.push(text);
    }
    if truncated {
        lines.push(format!("  … and {} more (truncated)", total - MAX_RESULTS));
    }
    Rendered {
        text: lines.join("\n"),
        count: total,
        truncated,
    }
}
