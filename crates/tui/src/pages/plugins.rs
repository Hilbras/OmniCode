//! `/plugins` — installed plugin manager (list, toggle, remove, reload).

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::AppState;
use crate::theme::Palette;

/// One row in `/plugins`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRow {
    pub id: String,
    pub version: String,
    pub source: String,
    pub enabled: bool,
}

impl PluginRow {
    pub fn load(state: &AppState) -> Vec<PluginRow> {
        let mut rows: Vec<PluginRow> = omnicode_sdk::plugins_runtime::installed(&state.home)
            .into_iter()
            .map(|plugin| {
                let enabled = state.config.plugins.allows(&plugin.id, plugin.enabled);
                PluginRow {
                    id: plugin.id,
                    version: plugin.version.unwrap_or_else(|| "?".into()),
                    source: plugin.source,
                    enabled,
                }
            })
            .collect();
        rows.sort_by(|a, b| a.id.cmp(&b.id));
        rows
    }
}

/// `Installed Plugins (N)` takeover page.
/// Keys: ↑↓ / j k · Space toggle · d remove (y/n confirm) · r reload · Esc/q.
pub struct PluginsPage {
    pub rows: Vec<PluginRow>,
    pub selected: usize,
    pub notice: Option<String>,
    pub error: Option<String>,
    pub confirm_remove: Option<String>,
}

impl PluginsPage {
    pub fn new(state: &AppState) -> Self {
        Self {
            rows: PluginRow::load(state),
            selected: 0,
            notice: None,
            error: None,
            confirm_remove: None,
        }
    }

    pub fn refresh(&mut self, state: &AppState) {
        self.rows = PluginRow::load(state);
        if self.selected >= self.rows.len() {
            self.selected = self.rows.len().saturating_sub(1);
        }
    }

    fn selected_row(&self) -> Option<&PluginRow> {
        self.rows.get(self.selected)
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        if let Some(id) = self.confirm_remove.clone() {
            match ev.printable() {
                Some('y') | Some('Y') => {
                    self.confirm_remove = None;
                    match omnicode_sdk::plugins::uninstall(&state.home, &id) {
                        Ok(()) => {
                            self.notice = Some(format!("Removed plugin {id}"));
                            self.error = None;
                        }
                        Err(err) => {
                            self.error = Some(err.to_string());
                            self.notice = None;
                        }
                    }
                    self.refresh(state);
                }
                Some('n') | Some('N') => {
                    self.confirm_remove = None;
                }
                _ => {}
            }
            return PageAction::Continue;
        }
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
            KeyCode::Char(' ') => {
                if let Some(row) = self.selected_row().cloned() {
                    let next = !row.enabled;
                    match omnicode_sdk::plugins::set_enabled(&state.home, &row.id, next) {
                        Ok(()) => {
                            self.notice = Some(format!(
                                "Plugin {} {}",
                                row.id,
                                if next { "enabled" } else { "disabled" }
                            ));
                            self.error = None;
                        }
                        Err(err) => {
                            self.error = Some(err.to_string());
                            self.notice = None;
                        }
                    }
                    self.refresh(state);
                }
                PageAction::Continue
            }
            _ => match ev.printable() {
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
                Some('d') => {
                    if let Some(row) = self.selected_row() {
                        self.confirm_remove = Some(row.id.clone());
                        self.notice = None;
                        self.error = None;
                    }
                    PageAction::Continue
                }
                Some('u') => {
                    if let Some(row) = self.selected_row().cloned() {
                        let source = std::path::Path::new(&row.source);
                        match omnicode_sdk::plugins::install_local(
                            &state.home,
                            source,
                            omnicode_sdk::plugins_runtime::engine_host_version(),
                        ) {
                            Ok(validated) => {
                                self.notice = Some(format!(
                                    "Updated plugin {} to {}",
                                    validated.manifest.name,
                                    validated.manifest.version.as_deref().unwrap_or("?")
                                ));
                                self.error = None;
                            }
                            Err(err) => {
                                self.error = Some(err.to_string());
                                self.notice = None;
                            }
                        }
                        self.refresh(state);
                    }
                    PageAction::Continue
                }
                Some('r') => {
                    self.refresh(state);
                    self.notice = Some("Reloaded plugins".into());
                    self.error = None;
                    PageAction::Continue
                }
                Some('q') => PageAction::Close,
                _ => PageAction::Continue,
            },
        }
    }

    pub fn lines(&self, _width: u16, palette: &Palette) -> Vec<Line<'static>> {
        let mut lines: Vec<Line<'static>> = vec![
            Line::from(Span::styled("─".repeat(60), palette.fg(palette.primary))),
            Line::from(vec![
                Span::styled(" Installed Plugins", palette.bold(palette.primary)),
                Span::styled(
                    format!(" ({})", self.rows.len()),
                    palette.fg(palette.text_dim),
                ),
            ]),
            Line::from(Span::styled(
                " ↑↓ navigate · Space toggle · u update · d remove · r reload · Esc cancel",
                palette.fg(palette.text_dim),
            )),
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
        if let Some(id) = &self.confirm_remove {
            lines.push(Line::from(Span::styled(
                format!("  Remove plugin {id}? (y/n)"),
                palette.fg(palette.warning),
            )));
        }
        if self.rows.is_empty() {
            lines.push(Line::from(Span::styled(
                "  No plugins installed.",
                palette.fg(palette.text_dim),
            )));
        } else {
            for (index, row) in self.rows.iter().enumerate() {
                let selected = index == self.selected;
                let pointer = if selected { "❯" } else { " " };
                let status = if row.enabled { "enabled" } else { "disabled" };
                lines.push(Line::from(vec![
                    Span::styled(format!("  {pointer} "), palette.bold(palette.primary)),
                    Span::styled(
                        row.id.clone(),
                        if selected {
                            palette.bold(palette.primary)
                        } else {
                            palette.fg(palette.text)
                        },
                    ),
                    Span::styled(
                        format!("  v{}", row.version),
                        palette.fg(palette.text_muted),
                    ),
                    Span::styled(
                        format!("  [{status}]"),
                        palette.fg(if row.enabled {
                            palette.success
                        } else {
                            palette.text_dim
                        }),
                    ),
                ]));
                lines.push(Line::from(Span::styled(
                    format!("    {}", row.source),
                    palette.fg(palette.text_dim),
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
