//! Model-facing formatting for LSP responses (diagnostics, hover, locations,
//! document/workspace symbols), with path relativization and result bounds.

use std::path::Path;

use serde_json::Value;

use crate::protocol::path_from_uri;
use crate::servers::MAX_RESULTS;

/// Rendered operation result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub count: usize,
    pub truncated: bool,
}

pub(crate) fn display_path(path: &Path, workspace: &Path) -> String {
    let relative = path.strip_prefix(workspace).unwrap_or(path);
    let text = relative.to_string_lossy().replace('\\', "/");
    if text.is_empty() {
        path.display().to_string().replace('\\', "/")
    } else {
        text
    }
}

pub(crate) fn display_uri(uri: &str, workspace: &Path) -> String {
    match path_from_uri(uri) {
        Some(path) => display_path(&path, workspace),
        None => uri.to_string(),
    }
}

pub(crate) fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn range_start(range: Option<&Value>) -> (u64, u64) {
    let start = range.and_then(|range| range.get("start"));
    let line = start
        .and_then(|point| point.get("line"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    let character = start
        .and_then(|point| point.get("character"))
        .and_then(Value::as_u64)
        .unwrap_or(0);
    (line, character)
}

fn severity_name(value: Option<&Value>) -> &'static str {
    match value.and_then(Value::as_u64) {
        Some(1) => "error",
        Some(2) => "warning",
        Some(3) => "information",
        Some(4) => "hint",
        _ => "diagnostic",
    }
}

pub fn render_diagnostics(path: &Path, workspace: &Path, diagnostics: &[Value]) -> Rendered {
    let display = display_path(path, workspace);
    let mut items: Vec<(u64, u64, String)> = diagnostics
        .iter()
        .map(|diagnostic| {
            let (line, character) = range_start(diagnostic.get("range"));
            let severity = severity_name(diagnostic.get("severity"));
            let message = one_line(
                diagnostic
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            );
            let mut line_text =
                format!("  {}:{} {}: {}", line + 1, character + 1, severity, message);
            let source = diagnostic
                .get("source")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty());
            let code = diagnostic.get("code").and_then(|code| match code {
                Value::String(text) if !text.trim().is_empty() => Some(text.trim().to_string()),
                Value::Number(number) => Some(number.to_string()),
                _ => None,
            });
            match (source, code) {
                (Some(source), Some(code)) => line_text.push_str(&format!(" [{source} {code}]")),
                (Some(source), None) => line_text.push_str(&format!(" [{source}]")),
                (None, Some(code)) => line_text.push_str(&format!(" [{code}]")),
                (None, None) => {}
            }
            (line, character, line_text)
        })
        .collect();
    items.sort_by_key(|(line, character, _)| (*line, *character));
    let total = items.len();
    if total == 0 {
        return Rendered {
            text: format!("No diagnostics reported for {display}."),
            count: 0,
            truncated: false,
        };
    }
    let truncated = total > MAX_RESULTS;
    let mut lines = vec![format!("Diagnostics for {display} ({total}):")];
    for (_, _, item) in items.iter().take(MAX_RESULTS) {
        lines.push(item.clone());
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

fn hover_contents(contents: &Value) -> String {
    match contents {
        Value::String(text) => text.clone(),
        Value::Array(items) => items
            .iter()
            .map(hover_contents)
            .filter(|text| !text.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        Value::Object(map) => {
            if let Some(value) = map.get("value").and_then(Value::as_str) {
                if let Some(language) = map.get("language").and_then(Value::as_str) {
                    format!("```{language}\n{value}\n```")
                } else {
                    value.to_string()
                }
            } else {
                serde_json::to_string_pretty(contents).unwrap_or_default()
            }
        }
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Format a `textDocument/hover` response.
pub fn render_hover(
    path: &Path,
    workspace: &Path,
    line1: u64,
    col1: u64,
    server: &str,
    value: &Value,
) -> Rendered {
    let display = display_path(path, workspace);
    let contents = value
        .get("contents")
        .map(hover_contents)
        .unwrap_or_default();
    if value.is_null() || contents.trim().is_empty() {
        return Rendered {
            text: format!("No hover information at {display}:{line1}:{col1}."),
            count: 0,
            truncated: false,
        };
    }
    Rendered {
        text: format!(
            "Hover at {display}:{line1}:{col1} ({server}):\n{}",
            contents.trim_end()
        ),
        count: 1,
        truncated: false,
    }
}

fn location_entry(value: &Value) -> Option<(String, u64, u64)> {
    if let Some(uri) = value.get("targetUri").and_then(Value::as_str) {
        let range = value
            .get("targetSelectionRange")
            .or_else(|| value.get("targetRange"));
        let (line, character) = range_start(range);
        return Some((uri.to_string(), line + 1, character + 1));
    }
    let uri = value.get("uri").and_then(Value::as_str)?;
    if let Some(location) = value.get("location") {
        return location_entry(location);
    }
    let (line, character) = range_start(value.get("range"));
    Some((uri.to_string(), line + 1, character + 1))
}

fn collect_locations(value: &Value) -> Vec<(String, u64, u64)> {
    match value {
        Value::Array(items) => items.iter().filter_map(location_entry).collect(),
        Value::Object(_) => location_entry(value).into_iter().collect(),
        _ => Vec::new(),
    }
}

fn render_locations(
    label: &str,
    none_label: &str,
    path: &Path,
    workspace: &Path,
    line1: u64,
    col1: u64,
    value: &Value,
) -> Rendered {
    let display = display_path(path, workspace);
    let locations = collect_locations(value);
    if locations.is_empty() {
        return Rendered {
            text: format!("{none_label} at {display}:{line1}:{col1}."),
            count: 0,
            truncated: false,
        };
    }
    let total = locations.len();
    let truncated = total > MAX_RESULTS;
    let mut lines = vec![format!("{label} for {display}:{line1}:{col1} ({total}):")];
    for (uri, line, column) in locations.iter().take(MAX_RESULTS) {
        lines.push(format!(
            "  {}:{}:{}",
            display_uri(uri, workspace),
            line,
            column
        ));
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

/// Format a `textDocument/definition` response.
pub fn render_definition(
    path: &Path,
    workspace: &Path,
    line1: u64,
    col1: u64,
    value: &Value,
) -> Rendered {
    render_locations(
        "Definitions",
        "No definition found",
        path,
        workspace,
        line1,
        col1,
        value,
    )
}

/// Format a `textDocument/references` response.
pub fn render_references(
    path: &Path,
    workspace: &Path,
    line1: u64,
    col1: u64,
    value: &Value,
) -> Rendered {
    render_locations(
        "References",
        "No references found",
        path,
        workspace,
        line1,
        col1,
        value,
    )
}
