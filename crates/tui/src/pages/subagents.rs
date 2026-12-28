//! `/subagents` — read-only discovered agent profiles browser (full-screen takeover).

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::SubagentRow;
use crate::theme::Palette;

/// `Subagents (N)` takeover page listing discovered profiles and their scope.
pub struct SubagentsPage {
    pub rows: Vec<SubagentRow>,
    pub selected: usize,
    pub page: usize,
    pub page_size: usize,
    pub error: Option<String>,
}

impl SubagentsPage {
    pub fn new(rows: Vec<SubagentRow>) -> Self {
        Self {
            rows,
            selected: 0,
            page: 0,
            page_size: 8,
            error: None,
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
        match ev.code {
            KeyCode::Escape => PageAction::Close,
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                self.page = (self.selected / self.page_size) * self.page_size;
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < self.rows.len() {
                    self.selected += 1;
                }
                self.page = (self.selected / self.page_size) * self.page_size;
                PageAction::Continue
            }
            KeyCode::Char('q') | KeyCode::Char('Q') if !ev.ctrl && !ev.alt => PageAction::Close,
            _ => match ev.printable() {
                Some('k') => {
                    self.selected = self.selected.saturating_sub(1);
                    self.page = (self.selected / self.page_size) * self.page_size;
                    PageAction::Continue
                }
                Some('j') => {
                    if self.selected + 1 < self.rows.len() {
                        self.selected += 1;
                    }
                    self.page = (self.selected / self.page_size) * self.page_size;
                    PageAction::Continue
                }
                _ => PageAction::Continue,
            },
        }
    }

    pub fn lines(&self, _width: u16, palette: &Palette) -> Vec<Line<'static>> {
        let mut lines: Vec<Line<'static>> = vec![
            Line::from(Span::styled("─".repeat(60), palette.fg(palette.primary))),
            Line::from(vec![
                Span::styled(" Subagents", palette.bold(palette.primary)),
                Span::styled(
                    format!(" ({})", self.rows.len()),
                    palette.fg(palette.text_dim),
                ),
            ]),
            Line::from(Span::styled(
                " ↑↓ navigate · Esc cancel",
                palette.fg(palette.text_dim),
            )),
            Line::from(""),
        ];
        if let Some(err) = &self.error {
            lines.push(Line::from(Span::styled(
                format!("  {err}"),
                palette.fg(palette.error),
            )));
            return lines;
        }
        if self.rows.is_empty() {
            lines.push(Line::from(Span::styled(
                "  No agent profiles available.",
                palette.fg(palette.text_dim),
            )));
        } else {
            let end = (self.page + self.page_size).min(self.rows.len());
            for (i, row) in self
                .rows
                .iter()
                .enumerate()
                .skip(self.page)
                .take(end.saturating_sub(self.page))
            {
                let sel = i == self.selected;
                let pointer = if sel { "❯" } else { " " };
                lines.push(Line::from(vec![
                    Span::styled(format!("  {pointer} "), palette.bold(palette.primary)),
                    Span::styled(
                        row.name.clone(),
                        if sel {
                            palette.bold(palette.primary)
                        } else {
                            palette.fg(palette.text)
                        },
                    ),
                    Span::styled(format!("  [{}]", row.scope), palette.fg(palette.text_muted)),
                ]));
                if !row.description.is_empty() {
                    lines.push(Line::from(Span::styled(
                        format!("    {}", row.description),
                        palette.fg(palette.text_dim),
                    )));
                }
                if let Some(when) = row.when_to_use.as_deref().filter(|w| !w.is_empty()) {
                    lines.push(Line::from(Span::styled(
                        format!("    when: {when}"),
                        palette.fg(palette.text_muted),
                    )));
                }
            }
            let below = self.rows.len().saturating_sub(end);
            if below > 0 {
                lines.push(Line::from(Span::styled(
                    format!(" ▼ {below} more"),
                    palette.fg(palette.text_muted),
                )));
            }
        }
        lines.push(Line::from(Span::styled(
            "─".repeat(60),
            palette.fg(palette.primary),
        )));
        lines
    }
}
