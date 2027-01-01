//! `/settings` — configuration and `tui.toml` overview (old Settings page).

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::AppState;
use crate::theme::Palette;
use crate::tui_prefs::{self, TuiPrefs};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsRow {
    pub label: String,
    pub value: String,
}

pub const SETTINGS_TABS: &[&str] = &["Config", "Preferences"];

pub struct SettingsPage {
    pub tab: usize,
    pub selected: usize,
    pub prefs: TuiPrefs,
    pub config_rows: Vec<SettingsRow>,
    pub pref_rows: Vec<SettingsRow>,
    pub error: Option<String>,
}

impl SettingsPage {
    pub fn new(state: &AppState) -> Self {
        let (prefs, error) = match tui_prefs::load(&state.home) {
            Ok(prefs) => (prefs, None),
            Err(err) => (TuiPrefs::default(), Some(err)),
        };
        let mut page = Self {
            tab: 0,
            selected: 0,
            prefs,
            config_rows: Vec::new(),
            pref_rows: Vec::new(),
            error,
        };
        page.rebuild(state);
        page
    }

    fn rebuild(&mut self, state: &AppState) {
        let (permission, _) = crate::state::permission_copy(state.permission_mode);
        let secondary = state
            .config
            .secondary_model
            .default_model
            .clone()
            .unwrap_or_else(|| "not set".into());
        let extra_dirs = if state.config.workspace.additional_dirs.is_empty() {
            "none".to_string()
        } else {
            state.config.workspace.additional_dirs.join(", ")
        };
        let providers = state
            .config
            .providers
            .keys()
            .filter(|id| id.as_str() != "managed:omnicode")
            .count();
        self.config_rows = vec![
            SettingsRow {
                label: "Model".into(),
                value: if state.model_alias.is_empty() {
                    "not set".into()
                } else {
                    state.model_alias.clone()
                },
            },
            SettingsRow {
                label: "Thinking effort".into(),
                value: state.thinking_effort.clone(),
            },
            SettingsRow {
                label: "Permission mode".into(),
                value: permission.to_string(),
            },
            SettingsRow {
                label: "Plan mode".into(),
                value: if state.plan_mode { "on" } else { "off" }.into(),
            },
            SettingsRow {
                label: "Theme".into(),
                value: state.theme.clone(),
            },
            SettingsRow {
                label: "Secondary model".into(),
                value: secondary,
            },
            SettingsRow {
                label: "Extra workspace dirs".into(),
                value: extra_dirs,
            },
            SettingsRow {
                label: "Experimental memory".into(),
                value: on_off(state.config.experimental.resolve_memory()),
            },
            SettingsRow {
                label: "Experimental file restore".into(),
                value: on_off(state.config.experimental.resolve_file_restore()),
            },
            SettingsRow {
                label: "Providers".into(),
                value: format!("{providers} configured"),
            },
            SettingsRow {
                label: "MCP servers".into(),
                value: format!("{} configured", state.servers.len()),
            },
        ];
        self.pref_rows = vec![
            SettingsRow {
                label: "Theme".into(),
                value: self
                    .prefs
                    .theme
                    .clone()
                    .unwrap_or_else(|| "dark (default)".into()),
            },
            SettingsRow {
                label: "Editor".into(),
                value: self
                    .prefs
                    .editor
                    .clone()
                    .unwrap_or_else(|| "$VISUAL / $EDITOR".into()),
            },
            SettingsRow {
                label: "Notifications".into(),
                value: pref_toggle(self.prefs.notifications),
            },
            SettingsRow {
                label: "Auto-update".into(),
                value: pref_toggle(self.prefs.auto_update),
            },
            SettingsRow {
                label: "File".into(),
                value: tui_prefs::path(&state.home).display().to_string(),
            },
        ];
        let len = self.rows().len();
        if self.selected >= len {
            self.selected = len.saturating_sub(1);
        }
    }

    pub fn rows(&self) -> &[SettingsRow] {
        if self.tab == 0 {
            &self.config_rows
        } else {
            &self.pref_rows
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        match ev.code {
            KeyCode::Escape => PageAction::Close,
            KeyCode::Tab | KeyCode::Left | KeyCode::Right | KeyCode::BackTab => {
                self.tab = (self.tab + 1) % SETTINGS_TABS.len();
                self.selected = 0;
                PageAction::Continue
            }
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < self.rows().len() {
                    self.selected += 1;
                }
                PageAction::Continue
            }
            _ => match ev.printable() {
                Some('q') | Some('Q') => PageAction::Close,
                Some('k') => {
                    self.selected = self.selected.saturating_sub(1);
                    PageAction::Continue
                }
                Some('j') => {
                    if self.selected + 1 < self.rows().len() {
                        self.selected += 1;
                    }
                    PageAction::Continue
                }
                Some('r') => {
                    match tui_prefs::load(&state.home) {
                        Ok(prefs) => {
                            self.prefs = prefs;
                            self.error = None;
                        }
                        Err(err) => self.error = Some(err),
                    }
                    self.rebuild(state);
                    PageAction::Continue
                }
                _ => PageAction::Continue,
            },
        }
    }

    pub fn lines(&self, width: u16, palette: &Palette) -> Vec<Line<'static>> {
        let w = (width as usize).clamp(50, 100);
        let mut lines = vec![
            Line::from(Span::styled("─".repeat(w), palette.fg(palette.primary))),
            Line::from(vec![
                Span::styled(" Settings", palette.bold(palette.primary)),
                Span::styled(
                    "  ↑↓ navigate · Tab switch tab · r reload · Esc close",
                    palette.fg(palette.text_dim),
                ),
            ]),
            Line::from(""),
        ];
        let mut tabs = Vec::new();
        for (index, label) in SETTINGS_TABS.iter().enumerate() {
            if index > 0 {
                tabs.push(Span::raw("   "));
            }
            if index == self.tab {
                tabs.push(Span::styled(
                    format!("[{label}]"),
                    palette.bold(palette.primary),
                ));
            } else {
                tabs.push(Span::styled(
                    label.to_string(),
                    palette.fg(palette.text_dim),
                ));
            }
        }
        lines.push(Line::from(tabs));
        lines.push(Line::from(""));
        if let Some(err) = &self.error {
            lines.push(Line::from(Span::styled(
                format!("  {err}"),
                palette.fg(palette.error),
            )));
        }
        if self.rows().is_empty() {
            lines.push(Line::from(Span::styled(
                "  No settings available.",
                palette.fg(palette.text_dim),
            )));
        } else {
            for (index, row) in self.rows().iter().enumerate() {
                let selected = index == self.selected;
                let pointer = if selected { "❯" } else { " " };
                lines.push(Line::from(vec![
                    Span::styled(format!("  {pointer} "), palette.bold(palette.primary)),
                    Span::styled(
                        format!("{:<26}", row.label),
                        if selected {
                            palette.bold(palette.primary)
                        } else {
                            palette.fg(palette.text)
                        },
                    ),
                    Span::styled(row.value.clone(), palette.fg(palette.text_dim)),
                ]));
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "─".repeat(w),
            palette.fg(palette.primary),
        )));
        lines
    }
}

fn on_off(value: bool) -> String {
    if value { "on".into() } else { "off".into() }
}

fn pref_toggle(value: Option<bool>) -> String {
    match value {
        Some(true) => "on".into(),
        Some(false) => "off".into(),
        None => "default".into(),
    }
}
