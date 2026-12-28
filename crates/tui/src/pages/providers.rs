//! `/provider` — provider manager (old TUI parity): grouped source rows, a
//! synthetic `[ Add New Platform ]` row, E change key, D delete `[y/N]`,
//! Enter select (opens the model picker scoped to that platform).

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::pages::providers_add::{AddFlow, AddOutcome};
use crate::pages::widgets::rule;
use crate::state::{AppState, ProviderRow};
use crate::theme::Palette;

const ADD_ROW_LABEL: &str = "[ Add New Platform ]";
const HEADER_HINT: &str = "↑↓ navigate · Enter select · E edit key · D delete · Esc cancel";
const PAGE_SIZE: usize = 8;

/// Sub-state inside the provider manager.
pub enum ProviderChild {
    None,
    /// Active add/edit-key flow (see `providers_add`).
    Add(Box<AddFlow>),
}

/// ` Providers` manager page.
pub struct ProvidersPage {
    pub rows: Vec<ProviderRow>,
    pub selected: usize,
    pub page: usize,
    pub page_size: usize,
    /// Armed delete confirmation (prompt label + provider ids) or `None`.
    pub confirm: Option<(String, Vec<String>)>,
    pub status: String,
    pub child: ProviderChild,
    /// Set when Enter on a provider row asks the app to open the model picker
    /// scoped to that platform.
    pub select_platform: Option<(String, Vec<String>)>,
}

impl ProvidersPage {
    pub fn new(state: &AppState) -> Self {
        let rows = state.provider_rows();
        let active_idx = rows.iter().position(|r| r.has_active).unwrap_or(0);
        let selected = active_idx.min(rows.len());
        Self {
            rows,
            selected,
            page: 0,
            page_size: PAGE_SIZE,
            confirm: None,
            status: String::new(),
            child: ProviderChild::None,
            select_platform: None,
        }
    }

    pub(crate) fn reload(&mut self, state: &AppState) {
        let keep = self.current_row().map(|r| r.id.clone());
        self.rows = state.provider_rows();
        if let Some(id) = keep
            && let Some(idx) = self.rows.iter().position(|r| r.id == id)
        {
            self.selected = idx;
        }
        if self.selected >= self.rows.len() {
            self.selected = self.rows.len().saturating_sub(1);
        }
        self.page = (self.selected / self.page_size) * self.page_size;
        self.confirm = None;
    }

    /// Real provider rows + the synthetic Add row.
    fn row_count(&self) -> usize {
        self.rows.len() + 1
    }

    fn is_add_row(&self, idx: usize) -> bool {
        idx >= self.rows.len()
    }

    fn current_row(&self) -> Option<&ProviderRow> {
        self.rows.get(self.selected)
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        if let ProviderChild::Add(flow) = &mut self.child {
            let outcome = flow.handle_key(ev, state);
            return self.apply_add_outcome(outcome, state);
        }
        if let Some((label, ids)) = self.confirm.clone() {
            let ch = ev.printable();
            if ch == Some('y') || ch == Some('Y') {
                for id in &ids {
                    crate::provider_runtime::remove_provider(state, id);
                }
                self.confirm = None;
                self.reload(state);
                self.status = if ids.len() == 1 {
                    format!("Removed provider {label}.")
                } else {
                    format!("Removed {} providers for {label}.", ids.len())
                };
            } else if ev.code == KeyCode::Escape || ch == Some('n') || ch == Some('N') {
                self.confirm = None;
            }
            return PageAction::Continue;
        }
        match ev.code {
            KeyCode::Escape => return PageAction::Close,
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                self.page = (self.selected / self.page_size) * self.page_size;
                return PageAction::Continue;
            }
            KeyCode::Down => {
                if self.selected + 1 < self.row_count() {
                    self.selected += 1;
                }
                self.page = (self.selected / self.page_size) * self.page_size;
                return PageAction::Continue;
            }
            KeyCode::Left | KeyCode::PageUp => {
                self.selected = self.selected.saturating_sub(self.page_size);
                self.page = (self.selected / self.page_size) * self.page_size;
                return PageAction::Continue;
            }
            KeyCode::Right | KeyCode::PageDown => {
                self.selected = (self.selected + self.page_size).min(self.row_count() - 1);
                self.page = (self.selected / self.page_size) * self.page_size;
                return PageAction::Continue;
            }
            KeyCode::Enter => {
                if self.is_add_row(self.selected) || self.rows.is_empty() {
                    self.child = ProviderChild::Add(Box::new(AddFlow::source_picker()));
                    return PageAction::Continue;
                }
                if let Some(row) = self.current_row().cloned() {
                    // Selecting a platform opens the model picker scoped to it
                    // (old TUI: a platform is active through its bound model).
                    self.select_platform = Some((row.label.clone(), row.provider_ids.clone()));
                }
                return PageAction::Continue;
            }
            _ => {}
        }
        match ev.printable() {
            Some('e') | Some('E') => {
                if let Some(row) = self.current_row().cloned() {
                    self.child = ProviderChild::Add(Box::new(AddFlow::edit_key_prompt(
                        row.provider_ids.clone(),
                        row.label.clone(),
                    )));
                }
            }
            Some('d') | Some('D') => {
                if let Some(row) = self.current_row().cloned() {
                    let prompt = if row.provider_ids.len() <= 1 {
                        format!("Delete platform \"{}\"?", row.label)
                    } else {
                        format!(
                            "Delete platform \"{}\" and all {} providers?",
                            row.label,
                            row.provider_ids.len()
                        )
                    };
                    self.confirm = Some((prompt, row.provider_ids.clone()));
                }
            }
            Some('a') | Some('A') => {
                self.child = ProviderChild::Add(Box::new(AddFlow::source_picker()));
            }
            _ => {}
        }
        PageAction::Continue
    }

    fn apply_add_outcome(&mut self, outcome: AddOutcome, state: &mut AppState) -> PageAction {
        match outcome {
            AddOutcome::Continue => PageAction::Continue,
            AddOutcome::Cancel => {
                self.child = ProviderChild::None;
                self.reload(state);
                PageAction::Continue
            }
            AddOutcome::Done { status, select } => {
                self.child = ProviderChild::None;
                self.reload(state);
                self.status = status;
                if let Some(ids) = select {
                    let label = ids.first().cloned().unwrap_or_default();
                    self.select_platform = Some((label, ids));
                }
                PageAction::Continue
            }
            AddOutcome::Notice(text) => {
                self.child = ProviderChild::None;
                self.reload(state);
                self.status = text;
                PageAction::Continue
            }
        }
    }

    pub fn lines(&self, palette: &Palette) -> Vec<Line<'static>> {
        self.lines_with_width(60, palette)
    }

    pub fn lines_with_width(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        if let ProviderChild::Add(flow) = &self.child {
            return flow.lines(width, palette);
        }
        let mut lines: Vec<Line<'static>> = vec![
            rule(width, palette),
            Line::from(Span::styled(" Providers", palette.bold(palette.primary))),
            Line::from(Span::styled(
                format!(" {HEADER_HINT}"),
                palette.fg(palette.text_muted),
            )),
            Line::from(""),
        ];
        let total = self.row_count();
        let start = self.page.min(total);
        let end = (start + self.page_size).min(total);
        if self.rows.is_empty() && start == 0 {
            lines.push(Line::from(Span::styled(
                "  No providers configured.",
                palette.fg(palette.text_muted),
            )));
        }
        for i in start..end {
            if i < self.rows.len() {
                let row = &self.rows[i];
                let sel = i == self.selected;
                let pointer = if sel { "❯" } else { " " };
                let label = clip(&row.label, width.saturating_sub(24));
                let mut spans = vec![
                    Span::styled(
                        format!("  {pointer} "),
                        if sel {
                            palette.bold(palette.primary)
                        } else {
                            palette.fg(palette.text_dim)
                        },
                    ),
                    Span::styled(
                        label,
                        if sel {
                            palette.bold(palette.primary)
                        } else {
                            palette.fg(palette.text)
                        },
                    ),
                ];
                if row.has_active {
                    spans.push(Span::styled("  ← current", palette.fg(palette.success)));
                }
                lines.push(Line::from(spans));
                if !row.base_url.is_empty() {
                    lines.push(Line::from(Span::styled(
                        format!("      {}", clip(&row.base_url, width.saturating_sub(8))),
                        palette.fg(palette.text_muted),
                    )));
                }
            } else {
                let sel = i == self.selected;
                let pointer = if sel { "❯" } else { " " };
                lines.push(Line::from(vec![
                    Span::styled(
                        format!("  {pointer} "),
                        if sel {
                            palette.bold(palette.primary)
                        } else {
                            palette.fg(palette.text_dim)
                        },
                    ),
                    Span::styled(
                        ADD_ROW_LABEL,
                        if sel {
                            palette.bold(palette.primary)
                        } else {
                            palette.fg(palette.primary)
                        },
                    ),
                ]));
            }
        }
        lines.push(Line::from(""));
        if let Some((label, _)) = &self.confirm {
            lines.push(Line::from(Span::styled(
                format!("  {label} [y/N]"),
                palette.bold(palette.warning),
            )));
        } else {
            let total_pages = total.div_ceil(self.page_size).max(1);
            if total_pages > 1 {
                let cur = start / self.page_size + 1;
                lines.push(Line::from(Span::styled(
                    format!(" Page {cur}/{total_pages}"),
                    palette.fg(palette.text_muted),
                )));
            }
            if !self.status.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!(" {}", self.status),
                    palette.fg(palette.success),
                )));
            }
        }
        lines.push(rule(width, palette));
        lines
    }
}

fn clip(text: &str, max: usize) -> String {
    if max == 0 || text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}
