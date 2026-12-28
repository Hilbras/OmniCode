//! Full-screen background agent activity viewer (old `AgentActivityViewer`).
//!
//! Rendered from the live `SubagentCard` snapshot: header with agent name,
//! description and status; a bordered, scrollable body with the latest
//! activity stream, tool calls and result/error. Keys: `↑↓` line, PgUp/PgDn
//! page, `g/G` top/bottom, `Ctrl+O` expand, `Q/Esc` close.

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::markdown::display_width;
use crate::subagent_model::{SubagentCard, SubagentToolStatus};
use crate::theme::Palette;
use crate::transcript::SubagentStatus;

#[derive(Debug, Clone)]
pub struct AgentActivityViewer {
    card: SubagentCard,
    scroll: std::cell::Cell<usize>,
    expanded: std::cell::Cell<bool>,
    follow_tail: std::cell::Cell<bool>,
}

impl AgentActivityViewer {
    pub fn new(card: SubagentCard) -> Self {
        Self {
            card,
            scroll: std::cell::Cell::new(0),
            expanded: std::cell::Cell::new(false),
            follow_tail: std::cell::Cell::new(true),
        }
    }

    pub fn refresh(&mut self, card: SubagentCard) {
        self.card = card;
    }

    pub fn card(&self) -> &SubagentCard {
        &self.card
    }

    pub fn handle_key(&self, ev: &KeyEvent, page_rows: usize) -> Option<bool> {
        match ev.code {
            KeyCode::Escape => Some(false),
            KeyCode::Char('q') | KeyCode::Char('Q') if !ev.ctrl && !ev.alt => Some(false),
            KeyCode::Up => {
                self.scroll.set(self.scroll.get().saturating_sub(1));
                self.follow_tail.set(false);
                Some(true)
            }
            KeyCode::Down => {
                self.scroll.set(self.scroll.get().saturating_add(1));
                self.follow_tail.set(false);
                Some(true)
            }
            KeyCode::PageUp => {
                self.scroll
                    .set(self.scroll.get().saturating_sub(page_rows.max(1)));
                self.follow_tail.set(false);
                Some(true)
            }
            KeyCode::PageDown => {
                self.scroll
                    .set(self.scroll.get().saturating_add(page_rows.max(1)));
                self.follow_tail.set(false);
                Some(true)
            }
            KeyCode::Home => {
                self.scroll.set(0);
                self.follow_tail.set(false);
                Some(true)
            }
            KeyCode::End => {
                self.follow_tail.set(true);
                Some(true)
            }
            _ => {
                if ev.is_ctrl('o') {
                    self.expanded.set(!self.expanded.get());
                    Some(true)
                } else {
                    match ev.printable() {
                        Some('g') => {
                            self.scroll.set(0);
                            self.follow_tail.set(false);
                            Some(true)
                        }
                        Some('G') => {
                            self.follow_tail.set(true);
                            Some(true)
                        }
                        _ => Some(false),
                    }
                }
            }
        }
    }

    pub fn lines(&self, width: u16, height: u16, palette: &Palette) -> Vec<Line<'static>> {
        let w = (width as usize).max(20);
        let h = (height as usize).max(6);
        let status_text = match self.card.status {
            SubagentStatus::Running => "Running",
            SubagentStatus::Completed => "Completed",
            SubagentStatus::Failed => "Failed",
            SubagentStatus::Stopped => "Stopped",
        };
        let status_style = match self.card.status {
            SubagentStatus::Running => palette.fg(palette.primary),
            SubagentStatus::Completed => palette.fg(palette.success),
            SubagentStatus::Failed => palette.fg(palette.error),
            SubagentStatus::Stopped => palette.fg(palette.warning),
        };
        let label = if self.card.description.is_empty() {
            format!("{} › {}", self.card.subagent_type, self.card.agent_id)
        } else {
            format!("{} › {}", self.card.subagent_type, self.card.description)
        };
        let mut header = vec![
            Span::styled(" Agent activity ", palette.bold(palette.primary)),
            Span::raw(" "),
            Span::styled(label, palette.bold(palette.text)),
            Span::raw("  "),
            Span::styled(status_text.to_string(), status_style),
        ];
        if let Some(model) = &self.card.model {
            header.push(Span::styled(
                format!("  {model}"),
                palette.fg(palette.text_muted),
            ));
        }
        if let Some(effort) = &self.card.effort {
            header.push(Span::styled(
                format!(" · {effort}"),
                palette.fg(palette.text_muted),
            ));
        }
        let mut lines = vec![Line::from(header), Line::from("")];
        let body = self.body_lines(w.saturating_sub(4).max(8), palette);
        let view_rows = h.saturating_sub(4).max(1);
        let max_scroll = body.len().saturating_sub(view_rows);
        let scroll = if self.follow_tail.get() {
            self.scroll.set(max_scroll);
            max_scroll
        } else {
            let s = self.scroll.get().min(max_scroll);
            self.scroll.set(s);
            s
        };
        let border = palette.fg(palette.primary);
        lines.push(Line::from(Span::styled(
            format!("┌{}┐", "─".repeat(w.saturating_sub(2))),
            border,
        )));
        for idx in 0..view_rows {
            let raw = body
                .get(scroll + idx)
                .and_then(|row| row.as_ref())
                .map(|l| {
                    l.spans
                        .iter()
                        .map(|s| s.content.as_ref())
                        .collect::<String>()
                })
                .unwrap_or_default();
            let clipped = clip_cells(&raw, w.saturating_sub(4));
            let pad = w.saturating_sub(4).saturating_sub(display_width(&clipped));
            lines.push(Line::from(vec![
                Span::styled("│ ", border),
                Span::raw(clipped),
                Span::raw(" ".repeat(pad + 1)),
                Span::styled("│", border),
            ]));
        }
        lines.push(Line::from(Span::styled(
            format!("└{}┘", "─".repeat(w.saturating_sub(2))),
            border,
        )));
        let total = body.len();
        let from = if total == 0 { 0 } else { scroll + 1 };
        let to = (scroll + view_rows).min(total);
        let percent = scroll
            .checked_mul(100)
            .and_then(|v| v.checked_div(max_scroll))
            .map(|v| v.min(100))
            .unwrap_or(100);
        let footer = format!(
            " ↑↓ line  PgUp/PgDn page  g/G top/bot  Ctrl+O {}  Q/Esc cancel   {from}-{to} / {total} ({percent}%) ",
            if self.expanded.get() {
                "collapse"
            } else {
                "expand"
            }
        );
        lines.push(Line::from(Span::styled(
            footer,
            palette.fg(palette.text_muted),
        )));
        lines
    }

    fn body_lines(&self, width: usize, palette: &Palette) -> Vec<Option<Line<'static>>> {
        let mut out: Vec<Option<Line<'static>>> = Vec::new();
        let dim = palette.fg(palette.text_dim);
        let muted = palette.fg(palette.text_muted);
        let activity = self.card.activity_text.trim();
        let thinking = self.card.thinking_text.trim();
        if !activity.is_empty() {
            for row in crate::markdown::render_markdown(activity, width, palette) {
                out.push(Some(row));
            }
        } else if !thinking.is_empty() {
            let rows: Vec<&str> = thinking.lines().collect();
            let start = rows.len().saturating_sub(4);
            for row in &rows[start..] {
                out.push(Some(Line::from(Span::styled(format!("  {row}"), dim))));
            }
        } else if self.card.status == SubagentStatus::Running {
            out.push(Some(Line::from(Span::styled(
                "  Waiting for activity…".to_string(),
                muted,
            ))));
        }
        if !self.card.tools.is_empty() {
            out.push(None);
            out.push(Some(Line::from(Span::styled(
                "Tools".to_string(),
                palette.bold(palette.primary),
            ))));
            for tool in &self.card.tools {
                let (mark, style) = match tool.status {
                    SubagentToolStatus::Running => ("● ", palette.fg(palette.text)),
                    SubagentToolStatus::Done => ("✓ ", palette.fg(palette.success)),
                    SubagentToolStatus::Failed => ("✗ ", palette.fg(palette.error)),
                };
                let verb = match tool.status {
                    SubagentToolStatus::Running => "Using",
                    _ => "Used",
                };
                let arg = tool
                    .key_arg
                    .as_deref()
                    .filter(|a| !a.is_empty())
                    .map(|a| format!(" ({})", clip_cells(a, width.saturating_sub(24))))
                    .unwrap_or_default();
                out.push(Some(Line::from(vec![
                    Span::styled(format!("  {mark}"), style),
                    Span::styled(
                        format!("{verb} {}", tool.name),
                        palette.bold(palette.primary),
                    ),
                    Span::styled(arg, muted),
                ])));
                let output = tool.output.trim();
                if !output.is_empty() {
                    let rows: Vec<&str> = output.lines().collect();
                    let expanded = self.expanded.get();
                    let take = if expanded { 8 } else { 1 };
                    let start = rows.len().saturating_sub(take);
                    for row in &rows[start..] {
                        out.push(Some(Line::from(Span::styled(
                            format!("    │ {}", clip_cells(row, width.saturating_sub(6))),
                            dim,
                        ))));
                    }
                    if !expanded && rows.len() > 1 {
                        out.push(Some(Line::from(Span::styled(
                            format!("    … {} more lines", rows.len() - 1),
                            muted,
                        ))));
                    }
                }
            }
        }
        if self.card.status == SubagentStatus::Failed && !self.card.summary.trim().is_empty() {
            out.push(None);
            out.push(Some(Line::from(Span::styled(
                "Failed".to_string(),
                palette.bold(palette.error),
            ))));
            for row in crate::markdown::wrap_plain(self.card.summary.trim(), width) {
                out.push(Some(Line::from(Span::styled(
                    row,
                    palette.fg(palette.error),
                ))));
            }
        } else if !self.card.summary.trim().is_empty()
            && self.card.status != SubagentStatus::Running
        {
            out.push(None);
            out.push(Some(Line::from(Span::styled(
                "Result".to_string(),
                palette.bold(palette.primary),
            ))));
            for row in crate::markdown::wrap_plain(self.card.summary.trim(), width) {
                out.push(Some(Line::from(Span::styled(row, dim))));
            }
        }
        if out.is_empty() {
            out.push(Some(Line::from(Span::styled(
                "  Waiting for activity…".to_string(),
                muted,
            ))));
        }
        out
    }
}

fn clip_cells(text: &str, width: usize) -> String {
    if display_width(text) <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let cw = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + cw + 1 > width {
            break;
        }
        out.push(ch);
        used += cw;
    }
    out.push('…');
    out
}
