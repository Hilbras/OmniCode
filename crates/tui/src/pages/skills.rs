//! `/skills` — read-only skills browser (full-screen takeover).

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::SkillRow;
use crate::theme::Palette;

/// `Available Skills (N)` takeover page. Keys: ↑↓ / k j · Esc / q.
pub struct SkillsPage {
    pub rows: Vec<SkillRow>,
    pub selected: usize,
    pub page: usize,
    pub page_size: usize,
    pub error: Option<String>,
}

impl SkillsPage {
    pub fn new(rows: Vec<SkillRow>) -> Self {
        Self {
            rows,
            selected: 0,
            page: 0,
            page_size: 8,
            error: None,
        }
    }

    pub fn new_error(error: impl Into<String>) -> Self {
        Self {
            rows: Vec::new(),
            selected: 0,
            page: 0,
            page_size: 8,
            error: Some(error.into()),
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
        match ev.code {
            KeyCode::Escape => PageAction::Close,
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                let ps = self.page_size;
                self.page = (self.selected / ps) * ps;
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < self.rows.len() {
                    self.selected += 1;
                }
                let ps = self.page_size;
                self.page = (self.selected / ps) * ps;
                PageAction::Continue
            }
            KeyCode::Char('q') | KeyCode::Char('Q') if !ev.ctrl && !ev.alt => PageAction::Close,
            _ => match ev.printable() {
                Some('k') => {
                    self.selected = self.selected.saturating_sub(1);
                    let ps = self.page_size;
                    self.page = (self.selected / ps) * ps;
                    PageAction::Continue
                }
                Some('j') => {
                    if self.selected + 1 < self.rows.len() {
                        self.selected += 1;
                    }
                    let ps = self.page_size;
                    self.page = (self.selected / ps) * ps;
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
                Span::styled(" Available Skills", palette.bold(palette.primary)),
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
                "  No skills available.",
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
                    Span::styled(
                        format!("  [{}]", row.source),
                        palette.fg(palette.text_muted),
                    ),
                ]));
                if !row.description.is_empty() {
                    lines.push(Line::from(Span::styled(
                        format!("    {}", row.description),
                        palette.fg(palette.text_dim),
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
