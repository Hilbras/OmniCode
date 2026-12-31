//! Full-screen approval preview (`ctrl+e`): the full command, file content, or
//! diff the user is about to approve, scrollable (old `ApprovalPreviewViewer`).

use omnicode_sdk::approvals::ApprovalRequest;
use ratatui::text::{Line, Span};

use crate::theme::Palette;

/// Build the preview body lines for one approval request (verbatim, no cap).
pub fn preview_lines(request: &ApprovalRequest) -> Vec<String> {
    match request.tool_name.as_str() {
        "Bash" => {
            let mut out = Vec::new();
            if let Some(cwd) = request
                .args
                .get("cwd")
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|value| !value.is_empty())
            {
                out.push(format!("cwd: {cwd}"));
            }
            if let Some(command) = request.args.get("command").and_then(|v| v.as_str()) {
                out.extend(command.lines().map(str::to_string));
            }
            out
        }
        "Write" | "RestoreFile" => {
            let path = args_path(&request.args);
            let content = request
                .args
                .get("content")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let mut out = vec![format!(
                "{path} ({} line{})",
                content.lines().count(),
                if content.lines().count() == 1 {
                    ""
                } else {
                    "s"
                }
            )];
            for (i, line) in content.lines().enumerate() {
                out.push(format!("{:>5}  {line}", i + 1));
            }
            out
        }
        "Edit" => {
            let path = args_path(&request.args);
            let old = request
                .args
                .get("old_string")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let new = request
                .args
                .get("new_string")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let mut out = vec![path];
            for line in old.lines() {
                out.push(format!("- {line}"));
            }
            for line in new.lines() {
                out.push(format!("+ {line}"));
            }
            out
        }
        "ApplyPatch" => {
            let patch = request
                .args
                .get("patch")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            patch.lines().map(str::to_string).collect()
        }
        _ => match serde_json::to_string_pretty(&request.args) {
            Ok(text) => text.lines().map(str::to_string).collect(),
            Err(_) => vec![request.args.to_string()],
        },
    }
}

fn args_path(args: &serde_json::Value) -> String {
    args.get("path")
        .or_else(|| args.get("file_path"))
        .and_then(|v| v.as_str())
        .unwrap_or("(unknown path)")
        .to_string()
}

/// Hard-wrap one preview line at `width` characters so no part of a long
/// command is silently clipped by the terminal.
fn wrap_preview_line(line: &str, width: usize) -> Vec<String> {
    let width = width.max(1);
    if line.is_empty() {
        return vec![String::new()];
    }
    let chars: Vec<char> = line.chars().collect();
    chars
        .chunks(width)
        .map(|chunk| chunk.iter().collect())
        .collect()
}

/// Render the expanded approval preview for the given terminal height.
pub fn preview_rows(
    request: &ApprovalRequest,
    scroll: usize,
    width: u16,
    height: u16,
    palette: &Palette,
) -> Vec<Line<'static>> {
    let w = (width as usize).max(20);
    let inner = w.saturating_sub(2).max(1);
    let body: Vec<String> = preview_lines(request)
        .iter()
        .flat_map(|line| wrap_preview_line(line, inner))
        .collect();
    let body_room = (height as usize).saturating_sub(5).max(1);
    let max_scroll = body.len().saturating_sub(body_room);
    let scroll = scroll.min(max_scroll);
    let mut lines: Vec<Line<'static>> = vec![
        Line::from(Span::styled(
            "─".repeat(w),
            palette.fg(palette.border_focus),
        )),
        Line::from(Span::styled(
            format!("  Approval preview · {}", request.tool_name),
            palette.bold(palette.border_focus),
        )),
        Line::from(""),
    ];
    for row in body.iter().skip(scroll).take(body_room) {
        lines.push(Line::from(Span::styled(
            format!("  {row}"),
            palette.fg(palette.text),
        )));
    }
    if body.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (empty)",
            palette.fg(palette.text_dim),
        )));
    }
    let position = if max_scroll == 0 {
        format!("{} lines", body.len())
    } else {
        format!(
            "lines {}-{} of {}",
            scroll + 1,
            (scroll + body_room).min(body.len()),
            body.len()
        )
    };
    lines.push(Line::from(Span::styled(
        format!("  {position} · ↑/↓ scroll · PgUp/PgDn · ctrl+e/Esc back"),
        palette.fg(palette.text_dim),
    )));
    lines.push(Line::from(Span::styled(
        "─".repeat(w),
        palette.fg(palette.border_focus),
    )));
    lines
}
