//! `/mcp` — MCP server manager (full-screen): list, add, edit, enable/disable, remove.

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::pages::form::{Form, FormField, FormOutcome};
use crate::pages::mcp_actions;
use crate::pages::mcp_forms::{build_config, edit_form, set_enabled};
use crate::pages::widgets::{ChoiceOption, ChoicePicker, PickerOutcome};
use crate::state::{AppState, ServerRow};
use crate::theme::Palette;

const TRANSPORTS: [&str; 3] = ["stdio", "http", "sse"];

/// Sub-state inside the MCP manager.
pub enum McpChild {
    None,
    /// `MCP server: <name>` action picker.
    Actions {
        name: String,
        picker: ChoicePicker,
    },
    /// Add/edit server form.
    Form {
        editing: Option<String>,
        form: Form,
    },
}

/// `MCP servers` takeover page.
pub struct McpPage {
    pub rows: Vec<ServerRow>,
    pub selected: usize,
    pub status: String,
    pub child: McpChild,
}

impl McpPage {
    pub fn new(state: &AppState) -> Self {
        Self {
            rows: state.server_rows(),
            selected: 0,
            status: String::new(),
            child: McpChild::None,
        }
    }

    fn reload(&mut self, state: &AppState) {
        let keep = self.rows.get(self.selected).map(|r| r.name.clone());
        self.rows = state.server_rows();
        if let Some(name) = keep
            && let Some(idx) = self.rows.iter().position(|r| r.name == name)
        {
            self.selected = idx;
        }
        if self.selected > self.rows.len() {
            self.selected = self.rows.len();
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        match &mut self.child {
            McpChild::Actions { name, picker } => {
                let outcome = picker.handle_key(ev);
                return match outcome {
                    PickerOutcome::Continue => PageAction::Continue,
                    PickerOutcome::Cancel => {
                        self.child = McpChild::None;
                        self.status.clear();
                        PageAction::Continue
                    }
                    PickerOutcome::Select(action) => {
                        let n = name.clone();
                        self.run_action(&n, &action, state);
                        PageAction::Continue
                    }
                };
            }
            McpChild::Form { editing, form } => {
                let editing_name = editing.clone();
                let outcome = form.handle_key(ev);
                return match outcome {
                    FormOutcome::Continue => PageAction::Continue,
                    FormOutcome::Cancel => {
                        self.child = McpChild::None;
                        self.status = "Adding an MCP server was cancelled.".into();
                        PageAction::Continue
                    }
                    FormOutcome::Submit(fields) => {
                        self.submit_form(editing_name, fields, state);
                        PageAction::Continue
                    }
                };
            }
            McpChild::None => {}
        }

        match ev.code {
            KeyCode::Escape => return PageAction::Close,
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                return PageAction::Continue;
            }
            KeyCode::Down => {
                if self.selected < self.rows.len() {
                    self.selected += 1;
                }
                return PageAction::Continue;
            }
            KeyCode::Enter => {
                if self.selected == self.rows.len() {
                    self.open_add_form();
                } else if let Some(row) = self.rows.get(self.selected).cloned() {
                    self.open_actions(&row);
                }
                return PageAction::Continue;
            }
            _ => {}
        }
        match ev.printable() {
            Some('k') => {
                self.selected = self.selected.saturating_sub(1);
            }
            Some('j') => {
                if self.selected < self.rows.len() {
                    self.selected += 1;
                }
            }
            Some('a') | Some('A') => self.open_add_form(),
            _ => {}
        }
        PageAction::Continue
    }

    fn open_add_form(&mut self) {
        let form = Form::new(
            "Add an MCP server",
            vec![
                FormField::text("Name", ""),
                FormField::cycle("Transport", &TRANSPORTS, "stdio"),
                FormField::text("Command", "").with_placeholder("npx"),
                FormField::text("Arguments", "").with_placeholder("(optional)"),
            ],
        )
        .submit_on_enter();
        self.child = McpChild::Form {
            editing: None,
            form,
        };
    }

    fn open_actions(&mut self, row: &ServerRow) {
        let mut options = vec![ChoiceOption::new(
            "test",
            "Test connection",
            "connect once, ping and report the result",
        )];
        if row.auth.starts_with("oauth") {
            options.push(ChoiceOption::new(
                "oauth",
                "OAuth login",
                "authorize this server with the OAuth loopback flow",
            ));
        }
        options.push(ChoiceOption::new(
            "edit",
            "Edit server",
            "change its name, command or URL",
        ));
        if row.enabled {
            options.push(ChoiceOption::new(
                "disable",
                "Disable server",
                "stop starting this server",
            ));
        } else {
            options.push(ChoiceOption::new(
                "enable",
                "Enable server",
                "start this server with the next session",
            ));
        }
        options.push(ChoiceOption::new(
            "remove",
            "Remove server",
            "delete this entry",
        ));
        self.child = McpChild::Actions {
            name: row.name.clone(),
            picker: ChoicePicker::new(format!("MCP server: {}", row.name), options)
                .with_hint("↑↓ navigate · Enter select · Esc cancel"),
        };
    }

    fn run_action(&mut self, name: &str, action: &str, state: &mut AppState) {
        match action {
            "test" => {
                if let Some(config) = state.servers.get(name) {
                    self.status =
                        mcp_actions::test_connection(name, config, &state.work_dir, &state.home);
                } else {
                    self.status = format!("\"{name}\" is not configured.");
                }
                self.child = McpChild::None;
            }
            "oauth" => {
                if let Some(config) = state.servers.get(name) {
                    self.status = mcp_actions::start_oauth_login(name, config, &state.home);
                }
                self.child = McpChild::None;
            }
            "edit" => {
                if let Some(cfg) = state.servers.get(name) {
                    let form = edit_form(name, cfg);
                    self.child = McpChild::Form {
                        editing: Some(name.to_string()),
                        form,
                    };
                } else {
                    self.child = McpChild::None;
                }
            }
            "enable" | "disable" => {
                let enable = action == "enable";
                if let Some(cfg) = state.servers.get_mut(name) {
                    set_enabled(cfg, enable);
                }
                state.save_servers();
                self.child = McpChild::None;
                self.reload(state);
                self.status = format!(
                    "{} the MCP server \"{name}\".",
                    if enable { "Enabled" } else { "Disabled" }
                );
            }
            "remove" => {
                state.servers.remove(name);
                state.save_servers();
                self.child = McpChild::None;
                self.reload(state);
                self.status = format!("Removed the MCP server \"{name}\".");
            }
            _ => {
                self.child = McpChild::None;
            }
        }
    }

    fn submit_form(
        &mut self,
        editing: Option<String>,
        fields: Vec<(String, String)>,
        state: &mut AppState,
    ) {
        let get = |label: &str| {
            fields
                .iter()
                .find(|(l, _)| l == label)
                .map(|(_, v)| v.trim().to_string())
                .unwrap_or_default()
        };
        let name = get("Name");
        let transport = get("Transport");
        let target = get("Command");
        let extra = get("Arguments");
        if name.is_empty() || target.is_empty() {
            self.status = "Name and command/URL are required.".into();
            return;
        }
        let config = build_config(&transport, &target, &extra);
        if let Some(old) = &editing
            && old != &name
        {
            state.servers.remove(old);
        }
        state.servers.insert(name.clone(), config);
        state.save_servers();
        self.child = McpChild::None;
        self.reload(state);
        self.status = format!("Added the MCP server \"{name}\".");
    }

    pub fn lines(&self, palette: &Palette) -> Vec<Line<'static>> {
        match &self.child {
            McpChild::Actions { picker, .. } => return picker.lines(palette),
            McpChild::Form { form, .. } => return form.lines(palette),
            McpChild::None => {}
        }
        let mut lines: Vec<Line<'static>> = vec![
            Line::from(Span::styled("─".repeat(60), palette.fg(palette.primary))),
            Line::from(Span::styled(
                format!(" MCP servers ({})", self.rows.len()),
                palette.bold(palette.primary),
            )),
            Line::from(Span::styled(
                " ↑↓ navigate · Enter actions · Esc cancel",
                palette.fg(palette.text_dim),
            )),
            Line::from(""),
        ];
        // Add row first (matches old TUI).
        let add_sel = self.selected == self.rows.len();
        let add_pointer = if add_sel { "❯" } else { " " };
        lines.push(Line::from(vec![
            Span::styled(format!(" {add_pointer} "), palette.bold(palette.primary)),
            Span::styled(
                "Add an MCP server".to_string(),
                if add_sel {
                    palette.bold(palette.primary)
                } else {
                    palette.fg(palette.text)
                },
            ),
        ]));
        for (i, row) in self.rows.iter().enumerate() {
            let sel = i == self.selected;
            let pointer = if sel { "❯" } else { " " };
            let status_color = if row.enabled {
                palette.success
            } else {
                palette.text_dim
            };
            lines.push(Line::from(vec![
                Span::styled(format!(" {pointer} "), palette.bold(palette.primary)),
                Span::styled(
                    row.name.clone(),
                    if sel {
                        palette.bold(palette.primary)
                    } else {
                        palette.fg(palette.text)
                    },
                ),
                Span::styled(
                    format!("  · {}", row.transport),
                    palette.fg(palette.text_dim),
                ),
                Span::styled(format!("  · {}", row.status), palette.fg(status_color)),
                Span::styled(
                    if row.auth.is_empty() {
                        String::new()
                    } else {
                        format!("  · {}", row.auth)
                    },
                    palette.fg(palette.text_dim),
                ),
            ]));
            if !row.target.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("     {}", row.target),
                    palette.fg(palette.text_muted),
                )));
            }
        }
        if !self.status.is_empty() {
            lines.push(Line::from(""));
            lines.push(Line::from(Span::styled(
                format!(" {}", self.status),
                palette.fg(palette.success),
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
