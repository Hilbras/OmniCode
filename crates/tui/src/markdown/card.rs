//! Tool card transcript rendering (old TUI card format).
//!
//! Collapsed finished card: header + up to 3 non-empty outcome rows (dim).
//! Running: moon-less header (`● Running a command · $ …` / `● Using Read (…)`).
//! Finishing changes the bullet colour (success/error) and the verb
//! (`Ran a command`, `Used Read`), matching the old `buildHeader` copy.

use ratatui::text::{Line, Span};

use crate::markdown::render::{GUTTER, MESSAGE_INDENT, wrap_plain};

use crate::theme::Palette;

/// Status of a structured tool card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    Running,
    Ok,
    Error,
}

/// Structured tool call rendered as an old-style transcript card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCard {
    pub name: String,
    pub args: String,
    pub output: String,
    pub is_error: bool,
    pub status: ToolStatus,
}

impl ToolCard {
    /// Short key detail extracted from the JSON args string.
    pub fn key_detail(&self) -> String {
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&self.args) else {
            return self.args.lines().next().unwrap_or("").trim().to_string();
        };
        let keys = match self.name.as_str() {
            "Bash" => &["command"][..],
            "Read" | "Write" | "Edit" | "ApplyPatch" => &["path", "file_path"][..],
            "Grep" | "Glob" => &["pattern"][..],
            "FetchURL" => &["url"][..],
            "WebSearch" => &["query"][..],
            "Agent" => &["description", "prompt"][..],
            _ => &[][..],
        };
        let mut candidates: Vec<String> = if keys.is_empty() {
            value
                .as_object()
                .map(|o| o.keys().cloned().collect())
                .unwrap_or_default()
        } else {
            keys.iter().map(|k| k.to_string()).collect()
        };
        for key in candidates.drain(..) {
            if let Some(v) = value.get(&key).and_then(|v| v.as_str())
                && !v.is_empty()
            {
                let first = v.lines().next().unwrap_or(v).trim();
                return if self.name == "Bash" && v.contains('\n') {
                    format!("{first}…")
                } else {
                    first.to_string()
                };
            }
        }
        String::new()
    }
}

/// Old `buildHeaderChip`: numeric stats appended after the header.
fn header_chip(card: &ToolCard) -> String {
    let non_empty = card.output.lines().filter(|l| !l.trim().is_empty()).count();
    match card.name.as_str() {
        "Read" => format!(
            " · {non_empty} {}",
            if non_empty == 1 { "line" } else { "lines" }
        ),
        "Bash" => {
            if card.is_error || non_empty <= 3 {
                String::new()
            } else {
                let hidden = non_empty - 1;
                format!(
                    " · {hidden} more {}",
                    if hidden == 1 { "line" } else { "lines" }
                )
            }
        }
        "Write" => {
            if let Ok(v) = serde_json::from_str::<serde_json::Value>(&card.args)
                && let Some(content) = v.get("content").and_then(|c| c.as_str())
            {
                let n = content.trim_end_matches('\n').lines().count();
                return format!(" · {n} {}", if n == 1 { "line" } else { "lines" });
            }
            String::new()
        }
        _ => String::new(),
    }
}

/// Render a tool card with running/finished/error header and collapsible outcome.
pub fn render_tool_card(
    card: &ToolCard,
    width: usize,
    palette: &Palette,
    expanded: bool,
) -> Vec<Line<'static>> {
    if card.name == "AskUserQuestion" {
        return crate::markdown::question_card::render_question_card(
            card, width, palette, expanded,
        );
    }
    let detail = card.key_detail();
    let mcp = decode_mcp_name(&card.name);
    let mut lines = vec![Line::from("")];
    let (bullet, bullet_style, label, label_style) = match card.status {
        ToolStatus::Running => (
            "● ",
            palette.fg(palette.text),
            if card.name == "Bash" {
                "Running a command".to_string()
            } else if let Some((_, tool)) = &mcp {
                tool.clone()
            } else {
                format!("Using {}", card.name)
            },
            palette.bold(palette.primary),
        ),
        ToolStatus::Ok => (
            "● ",
            palette.fg(palette.success),
            if card.name == "Bash" {
                "Ran a command".to_string()
            } else if let Some((_, tool)) = &mcp {
                tool.clone()
            } else {
                format!("Used {}", card.name)
            },
            palette.bold(palette.primary),
        ),
        ToolStatus::Error => (
            "✗ ",
            palette.fg(palette.error),
            if card.name == "Bash" {
                "Ran a command".to_string()
            } else if let Some((_, tool)) = &mcp {
                tool.clone()
            } else {
                format!("Used {}", card.name)
            },
            palette.bold(palette.error),
        ),
    };
    let dim = palette.fg(palette.text_dim);
    let mut spans = vec![
        Span::raw(GUTTER),
        Span::styled(bullet, bullet_style),
        Span::styled(label, label_style),
    ];
    if let Some((server, tool)) = &mcp {
        // Old TUI MCP header: `<bullet>Using <tool> · MCP/<server>`.
        let verb = match card.status {
            ToolStatus::Running => "Using",
            _ => "Used",
        };
        spans = vec![
            Span::raw(GUTTER),
            Span::styled(bullet, bullet_style),
            Span::styled(format!("{verb} {tool}"), label_style),
            Span::styled(format!(" · MCP/{server}"), dim),
        ];
    }
    if card.name == "Bash" && !detail.is_empty() {
        spans.push(Span::styled(" · $ ", dim));
        let chip = header_chip(card);
        let used: usize = spans
            .iter()
            .map(|s| s.content.chars().count())
            .sum::<usize>()
            + chip.chars().count();
        let room = width.saturating_sub(used).max(4);
        let clipped = clip_head(&detail, room);
        spans.push(Span::styled(clipped, dim));
        if !chip.is_empty() {
            spans.push(Span::styled(chip, dim));
        }
    } else if !detail.is_empty() {
        let chip = header_chip(card);
        let base = format!(" ({detail}){chip}");
        let used: usize = spans.iter().map(|s| s.content.chars().count()).sum();
        let room = width.saturating_sub(used).max(4);
        let clipped = clip_head(&base, room);
        spans.push(Span::styled(clipped, dim));
    }
    lines.push(Line::from(spans));

    // TodoList: the authoritative list is shown in the dedicated TodoPanel
    // before the input area, so repeating the text dump here is pure clutter.
    // Keep the headline, drop the body (old `ToolCallComponent.buildContent`).
    if omnicode_sdk::todo::is_todo_tool(&card.name) && card.status == ToolStatus::Ok {
        return lines;
    }
    // Outputs that start with a `<system-reminder>` tag are harness-injected
    // reminders piggy-backing on a tool result: suppress the body while keeping
    // the header chip intact.
    if card.output.trim_start().starts_with("<system-reminder>") {
        return lines;
    }

    if expanded {
        // Expanded body: full command/output indented under the message indent.
        if card.name == "Bash" && !detail.is_empty() && !card.output.is_empty() {
            lines.push(Line::from(Span::styled(
                format!("{GUTTER}{MESSAGE_INDENT}$ {detail}"),
                palette.fg(palette.text_dim),
            )));
        }
        for row in card.output.lines().map(|l| l.trim_end()) {
            if row.trim().is_empty() {
                continue;
            }
            for wrapped in wrap_plain(row, width.saturating_sub(4).max(8)) {
                lines.push(Line::from(Span::styled(
                    format!("{GUTTER}{MESSAGE_INDENT}  {wrapped}"),
                    if card.is_error {
                        palette.fg(palette.error)
                    } else {
                        palette.fg(palette.text_dim)
                    },
                )));
            }
        }
        return lines;
    }

    // Collapsed outcome rows.
    let non_empty: Vec<String> = card
        .output
        .lines()
        .map(|l| l.trim_end().to_string())
        .filter(|l| !l.trim().is_empty())
        .collect();
    if non_empty.is_empty() {
        return lines;
    }
    let prefix = format!("{GUTTER}{MESSAGE_INDENT}");
    let row_style = if card.is_error {
        palette.fg(palette.error)
    } else {
        dim
    };
    if non_empty.len() <= 3 {
        for row in &non_empty {
            lines.push(Line::from(Span::styled(
                format!("{prefix}{}", clip_head(row, width.saturating_sub(3))),
                row_style,
            )));
        }
    } else {
        let keep = if card.name == "Bash" {
            non_empty.last().cloned().unwrap_or_default()
        } else {
            non_empty.first().cloned().unwrap_or_default()
        };
        let marker = if card.name == "Bash" { "… " } else { "" };
        let suffix = if card.name == "Bash" { "" } else { " …" };
        lines.push(Line::from(Span::styled(
            format!(
                "{prefix}{marker}{}{suffix}",
                clip_head(&keep, width.saturating_sub(6))
            ),
            row_style,
        )));
    }
    lines
}

/// Keep the start of `text` within `width` display columns, `…` on overflow.
pub(crate) fn clip_head(text: &str, width: usize) -> String {
    if text.chars().count() <= width {
        return text.to_string();
    }
    let cut: String = text.chars().take(width.saturating_sub(1)).collect();
    format!("{cut}…")
}

/// Decode `mcp__<server>__<tool>` into `(server, tool)` (old
/// `decodeMcpToolName`); `None` for regular tools.
fn decode_mcp_name(name: &str) -> Option<(String, String)> {
    let rest = name.strip_prefix("mcp__")?;
    let (server, tool) = rest.split_once("__")?;
    if server.is_empty() || tool.is_empty() {
        return None;
    }
    Some((server.to_string(), tool.to_string()))
}
