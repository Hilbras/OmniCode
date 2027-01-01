//! `/experiments` — toggle experimental feature flags in `[experimental]`.

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::AppState;
use crate::theme::Palette;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExperimentRow {
    pub key: &'static str,
    pub label: &'static str,
    pub detail: &'static str,
    pub enabled: bool,
    pub env_override: Option<String>,
}

pub struct ExperimentsPage {
    pub rows: Vec<ExperimentRow>,
    pub selected: usize,
    pub notice: Option<String>,
    pub error: Option<String>,
}

impl ExperimentsPage {
    pub fn new(state: &AppState) -> Self {
        let mut page = Self {
            rows: Vec::new(),
            selected: 0,
            notice: None,
            error: None,
        };
        page.rebuild(state);
        page
    }

    fn rebuild(&mut self, state: &AppState) {
        let memory_env = env_value(omnicode_config::EXPERIMENTAL_MEMORY_ENV);
        let restore_env = env_value(omnicode_config::experimental::EXPERIMENTAL_FILE_RESTORE_ENV);
        self.rows = vec![
            ExperimentRow {
                key: "memory",
                label: "Memory",
                detail: "Experimental memory store, retrieval and prompt injection.",
                enabled: state.config.experimental.resolve_memory(),
                env_override: memory_env,
            },
            ExperimentRow {
                key: "file_restore",
                label: "File restore",
                detail: "History-backed file restore (`RestoreFile` and /restore).",
                enabled: state.config.experimental.resolve_file_restore(),
                env_override: restore_env,
            },
        ];
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        match ev.code {
            KeyCode::Escape => PageAction::Close,
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < self.rows.len() {
                    self.selected += 1;
                }
                PageAction::Continue
            }
            KeyCode::Char(' ') | KeyCode::Enter => {
                let Some(row) = self.rows.get(self.selected).cloned() else {
                    return PageAction::Continue;
                };
                let next = !row.enabled;
                match row.key {
                    "memory" => state.config.experimental.memory = Some(next),
                    "file_restore" => state.config.experimental.file_restore = Some(next),
                    _ => return PageAction::Continue,
                }
                state.save_config();
                self.rebuild(state);
                self.notice = Some(format!(
                    "{} {}",
                    row.label,
                    if next { "enabled" } else { "disabled" }
                ));
                self.error = None;
                PageAction::Continue
            }
            _ => match ev.printable() {
                Some('q') | Some('Q') => PageAction::Close,
                Some('k') => {
                    self.selected = self.selected.saturating_sub(1);
                    PageAction::Continue
                }
                Some('j') => {
                    if self.selected + 1 < self.rows.len() {
                        self.selected += 1;
                    }
                    PageAction::Continue
                }
                _ => PageAction::Continue,
            },
        }
    }

    pub fn lines(&self, _width: u16, palette: &Palette) -> Vec<Line<'static>> {
        let mut lines = vec![
            Line::from(Span::styled("─".repeat(60), palette.fg(palette.primary))),
            Line::from(vec![
                Span::styled(" Experiments", palette.bold(palette.primary)),
                Span::styled(
                    "  ↑↓ navigate · Space toggle · Esc close",
                    palette.fg(palette.text_dim),
                ),
            ]),
            Line::from(""),
        ];
        if let Some(notice) = &self.notice {
            lines.push(Line::from(Span::styled(
                format!("  {notice}"),
                palette.fg(palette.success),
            )));
        }
        if let Some(error) = &self.error {
            lines.push(Line::from(Span::styled(
                format!("  {error}"),
                palette.fg(palette.error),
            )));
        }
        for (index, row) in self.rows.iter().enumerate() {
            let selected = index == self.selected;
            let pointer = if selected { "❯" } else { " " };
            let status = if row.enabled { "on " } else { "off" };
            let mut spans = vec![
                Span::styled(format!("  {pointer} "), palette.bold(palette.primary)),
                Span::styled(
                    format!("[{status}] "),
                    palette.fg(if row.enabled {
                        palette.success
                    } else {
                        palette.text_dim
                    }),
                ),
                Span::styled(
                    row.label,
                    if selected {
                        palette.bold(palette.primary)
                    } else {
                        palette.fg(palette.text)
                    },
                ),
            ];
            if let Some(env) = &row.env_override {
                spans.push(Span::styled(
                    format!("  (env: {env})"),
                    palette.fg(palette.warning),
                ));
            }
            lines.push(Line::from(spans));
            lines.push(Line::from(Span::styled(
                format!("      {}", row.detail),
                palette.fg(palette.text_dim),
            )));
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "─".repeat(60),
            palette.fg(palette.primary),
        )));
        lines
    }
}

fn env_value(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}
