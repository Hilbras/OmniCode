//! `/connectors` — read-only status view of the managed account, providers,
//! MCP servers and installed plugins (spec 0028a).

use omnicode_egress::CredentialStore;

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::AppState;
use crate::theme::Palette;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectorRow {
    pub kind: &'static str,
    pub name: String,
    pub status: String,
    pub detail: String,
}

pub struct ConnectorsPage {
    pub rows: Vec<ConnectorRow>,
    pub selected: usize,
    pub error: Option<String>,
}

impl ConnectorsPage {
    pub fn new(state: &AppState) -> Self {
        let mut rows = Vec::new();
        let mut error = None;
        match omnicode_auth::ManagedAccount::new(&state.home).status() {
            Ok(status) => rows.push(ConnectorRow {
                kind: "Account",
                name: "managed:omnicode".into(),
                status: if status.has_token || status.has_api_key {
                    "connected".into()
                } else {
                    "not signed in".into()
                },
                detail: format!("{} ({})", status.base_url, status.region.as_str()),
            }),
            Err(err) => error = Some(format!("Account status unavailable: {err}")),
        }
        let creds = CredentialStore::new(&state.home);
        for provider in state.provider_rows() {
            if !provider.configured {
                continue;
            }
            let has_key = creds.get(&provider.id).is_some()
                || provider.provider_ids.iter().any(|id| {
                    state.config.providers.get(id).is_some_and(|entry| {
                        entry.api_key_env.is_some()
                            || entry.api_key_envs.iter().any(|name| !name.is_empty())
                    })
                });
            rows.push(ConnectorRow {
                kind: "Provider",
                name: provider.label,
                status: if has_key {
                    "ready".into()
                } else {
                    "missing key".into()
                },
                detail: provider.base_url,
            });
        }
        for server in state.server_rows() {
            rows.push(ConnectorRow {
                kind: "MCP",
                name: server.name,
                status: if server.enabled {
                    "enabled".into()
                } else {
                    "disabled".into()
                },
                detail: format!("{} {}", server.transport, server.target),
            });
        }
        for plugin in omnicode_sdk::plugins_runtime::installed(&state.home) {
            let enabled = state.config.plugins.allows(&plugin.id, plugin.enabled);
            rows.push(ConnectorRow {
                kind: "Plugin",
                name: plugin.id,
                status: if enabled {
                    "enabled".into()
                } else {
                    "disabled".into()
                },
                detail: format!(
                    "v{} · {}",
                    plugin.version.as_deref().unwrap_or("?"),
                    plugin.source
                ),
            });
        }
        Self {
            rows,
            selected: 0,
            error,
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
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
                Span::styled(" Connectors", palette.bold(palette.primary)),
                Span::styled(
                    format!(" ({})", self.rows.len()),
                    palette.fg(palette.text_dim),
                ),
                Span::styled("  ↑↓ navigate · Esc close", palette.fg(palette.text_dim)),
            ]),
            Line::from(""),
        ];
        if let Some(error) = &self.error {
            lines.push(Line::from(Span::styled(
                format!("  {error}"),
                palette.fg(palette.error),
            )));
        }
        if self.rows.is_empty() {
            lines.push(Line::from(Span::styled(
                "  No connectors configured.",
                palette.fg(palette.text_dim),
            )));
        }
        for (index, row) in self.rows.iter().enumerate() {
            let selected = index == self.selected;
            let pointer = if selected { "❯" } else { " " };
            lines.push(Line::from(vec![
                Span::styled(format!("  {pointer} "), palette.bold(palette.primary)),
                Span::styled(format!("[{}] ", row.kind), palette.fg(palette.text_muted)),
                Span::styled(
                    row.name.clone(),
                    if selected {
                        palette.bold(palette.primary)
                    } else {
                        palette.fg(palette.text)
                    },
                ),
                Span::styled(format!("  {}", row.status), palette.fg(palette.text_dim)),
            ]));
            if !row.detail.is_empty() {
                lines.push(Line::from(Span::styled(
                    format!("      {}", row.detail),
                    palette.fg(palette.text_muted),
                )));
            }
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "─".repeat(60),
            palette.fg(palette.primary),
        )));
        lines
    }
}
