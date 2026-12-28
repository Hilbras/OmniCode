//! `/memory` command parser, row model and takeover page (spec 0022c).

use omnicode_sdk::memory::{MemoryRecord, MemoryScope};
use omnicode_sdk::memory_control::{self, MEMORY_DISABLED_MESSAGE, MEMORY_NOT_FOUND_MESSAGE};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::AppState;
use crate::theme::Palette;

pub const MEMORY_SCOPES: &[&str] = &["global", "workspace", "repository", "session", "channel"];
pub const MEMORY_STATUSES: &[&str] = &["active", "superseded", "expired", "invalidated", "all"];

/// Parsed `/memory` subcommand (old CLI `parseMemoryCommand` + pending/approve).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedMemoryCommand {
    List {
        scope: Option<String>,
        status: Option<String>,
    },
    Show {
        id: String,
    },
    Confirm {
        id: String,
    },
    Forget {
        id: String,
        reason: Option<String>,
    },
    Export {
        path: Option<String>,
    },
    Pending,
    Approve {
        id: Option<String>,
    },
    Error {
        message: String,
    },
}

/// Parse `/memory` arguments (text after the command name).
pub fn parse_memory_command(raw_args: &str) -> ParsedMemoryCommand {
    let trimmed = raw_args.trim();
    let tokens: Vec<&str> = if trimmed.is_empty() {
        Vec::new()
    } else {
        trimmed.split_whitespace().collect()
    };
    let Some((head, rest)) = tokens.split_first().map(|(head, rest)| (*head, rest)) else {
        return ParsedMemoryCommand::List {
            scope: None,
            status: None,
        };
    };
    if head == "list" {
        let mut scope: Option<String> = None;
        let mut status: Option<String> = None;
        for token in rest {
            if MEMORY_SCOPES.contains(token) {
                scope = Some((*token).to_string());
            } else if MEMORY_STATUSES.contains(token) {
                status = Some((*token).to_string());
            } else {
                return ParsedMemoryCommand::Error {
                    message: format!(
                        "Unknown filter \"{token}\". Scopes: {}. Statuses: {}.",
                        MEMORY_SCOPES.join(", "),
                        MEMORY_STATUSES.join(", ")
                    ),
                };
            }
        }
        return ParsedMemoryCommand::List { scope, status };
    }
    if head == "export" {
        let path = rest.join(" ");
        return ParsedMemoryCommand::Export {
            path: (!path.trim().is_empty()).then(|| path.trim().to_string()),
        };
    }
    if head == "pending" {
        return ParsedMemoryCommand::Pending;
    }
    if head == "approve" {
        return ParsedMemoryCommand::Approve {
            id: rest.first().map(|id| (*id).to_string()),
        };
    }
    if matches!(head, "show" | "confirm" | "forget") {
        let Some(id) = rest.first() else {
            return ParsedMemoryCommand::Error {
                message: format!("Usage: /memory {head} <id>"),
            };
        };
        let id = (*id).to_string();
        return match head {
            "show" => ParsedMemoryCommand::Show { id },
            "confirm" => ParsedMemoryCommand::Confirm { id },
            _ => {
                let reason = rest[1..].join(" ");
                ParsedMemoryCommand::Forget {
                    id,
                    reason: (!reason.trim().is_empty()).then(|| reason.trim().to_string()),
                }
            }
        };
    }
    ParsedMemoryCommand::Error {
        message: format!(
            "Unknown subcommand \"{head}\". Usage: /memory [list [scope] [status] | show <id> | confirm <id> | forget <id> [reason] | export [path] | pending | approve [id]]"
        ),
    }
}

/// One row in the `/memory` list page.
#[derive(Debug, Clone, PartialEq)]
pub struct MemoryRow {
    pub record: MemoryRecord,
    pub scope: String,
    pub trust: String,
    pub preview: String,
}

fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

/// Old `describeScope` adapted to the v2 scope labels.
pub fn describe_scope(scope: &MemoryScope) -> String {
    match scope {
        MemoryScope::Global => "global".to_string(),
        MemoryScope::Workspace { workspace_id } => {
            format!("workspace:{}", short_id(workspace_id))
        }
        MemoryScope::Repository { repository_id } => {
            format!("repository:{}", short_id(repository_id))
        }
        MemoryScope::Session { session_id } => format!("session:{}", short_id(session_id)),
        MemoryScope::Channel { channel_id } => format!("channel:{}", short_id(channel_id)),
    }
}

/// Old `describeTrust`: trust plus `(stale)` flags.
pub fn describe_trust(record: &MemoryRecord) -> String {
    if record.stale {
        format!("{} (stale)", record.trust.as_str())
    } else {
        record.trust.as_str().to_string()
    }
}

pub fn truncate_content(content: &str, max_chars: usize) -> String {
    let single = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if single.chars().count() <= max_chars {
        return single;
    }
    let mut out: String = single.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

pub fn memory_row(record: MemoryRecord) -> MemoryRow {
    MemoryRow {
        scope: describe_scope(&record.scope),
        trust: describe_trust(&record),
        preview: truncate_content(&record.content, 70),
        record,
    }
}

pub use super::memory_render::record_lines;

/// Full-screen `/memory` browser page.
pub struct MemoryPage {
    pub rows: Vec<MemoryRow>,
    pub selected: usize,
    pub scope: Option<String>,
    pub status: String,
    pub detail: Option<MemoryRow>,
    pub notice: Option<String>,
    pub error: Option<String>,
}

impl MemoryPage {
    pub fn new(rows: Vec<MemoryRow>, scope: Option<String>, status: Option<String>) -> Self {
        Self {
            rows,
            selected: 0,
            scope,
            status: status.unwrap_or_else(|| "active".to_string()),
            detail: None,
            notice: None,
            error: None,
        }
    }

    pub fn refresh(&mut self, state: &AppState) {
        let selected_id = self
            .rows
            .get(self.selected)
            .map(|row| row.record.id.clone());
        match memory_control::list_memories(
            &state.config,
            &state.home,
            &state.work_dir,
            state.session_id.as_deref(),
            self.scope.as_deref(),
            Some(&self.status),
            None,
        ) {
            Ok(list) => {
                self.rows = list.records.into_iter().map(memory_row).collect();
                if let Some(id) = selected_id
                    && let Some(index) = self.rows.iter().position(|row| row.record.id == id)
                {
                    self.selected = index;
                }
                self.clamp_selection();
            }
            Err(error) => self.error = Some(error.message),
        }
    }

    fn clamp_selection(&mut self) {
        if self.rows.is_empty() {
            self.selected = 0;
        } else if self.selected >= self.rows.len() {
            self.selected = self.rows.len() - 1;
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        if self.detail.is_some() {
            match ev.code {
                KeyCode::Escape | KeyCode::Enter => self.detail = None,
                _ => match ev.printable() {
                    Some('q') | Some('Q') => self.detail = None,
                    _ => {}
                },
            }
            return PageAction::Continue;
        }
        match ev.code {
            KeyCode::Escape => return PageAction::Close,
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                return PageAction::Continue;
            }
            KeyCode::Down => {
                if self.selected + 1 < self.rows.len() {
                    self.selected += 1;
                }
                return PageAction::Continue;
            }
            KeyCode::Enter => {
                if let Some(row) = self.rows.get(self.selected).cloned() {
                    self.detail = Some(row);
                }
                return PageAction::Continue;
            }
            _ => {}
        }
        match ev.printable() {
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
            Some('r') => {
                self.notice = None;
                self.error = None;
                self.refresh(state);
                PageAction::Continue
            }
            Some('c') => {
                self.confirm_selected(state);
                PageAction::Continue
            }
            Some('f') => {
                self.forget_selected(state);
                PageAction::Continue
            }
            _ => PageAction::Continue,
        }
    }

    fn confirm_selected(&mut self, state: &mut AppState) {
        let Some(row) = self.rows.get(self.selected).cloned() else {
            return;
        };
        let now = now_ms();
        match memory_control::confirm_memory(
            &state.config,
            &state.home,
            &state.work_dir,
            state.session_id.as_deref(),
            &row.record.id,
            now,
        ) {
            Ok(memory_control::MemoryConfirmOutcome::Confirmed(_)) => {
                self.notice = Some(format!("Memory confirmed: {}", row.record.id));
                self.error = None;
            }
            Ok(memory_control::MemoryConfirmOutcome::Unchanged(_, reason)) => {
                self.notice = Some(format!("Memory unchanged: {reason}"));
                self.error = None;
            }
            Ok(memory_control::MemoryConfirmOutcome::NotFound) => {
                self.error = Some(MEMORY_NOT_FOUND_MESSAGE.to_string());
            }
            Ok(memory_control::MemoryConfirmOutcome::NotActive(_)) => {
                self.error =
                    Some("Memory is not active. Run /memory list to see the current state.".into());
            }
            Err(error) => self.error = Some(format!("Memory update failed: {}", error.message)),
        }
        self.refresh(state);
    }

    fn forget_selected(&mut self, state: &mut AppState) {
        let Some(row) = self.rows.get(self.selected).cloned() else {
            return;
        };
        let now = now_ms();
        match memory_control::forget_memory(
            &state.config,
            &state.home,
            &state.work_dir,
            state.session_id.as_deref(),
            &row.record.id,
            None,
            now,
        ) {
            Ok(memory_control::MemoryForgetOutcome::Forgotten(_)) => {
                self.notice = Some(format!("Memory forgotten: {}", row.record.id));
                self.error = None;
            }
            Ok(memory_control::MemoryForgetOutcome::NotFound) => {
                self.error = Some(MEMORY_NOT_FOUND_MESSAGE.to_string());
            }
            Ok(memory_control::MemoryForgetOutcome::NotActive(_)) => {
                self.error =
                    Some("Memory is not active. Run /memory list to see the current state.".into());
            }
            Err(error) => self.error = Some(format!("Memory update failed: {}", error.message)),
        }
        self.refresh(state);
    }

    pub fn lines(&self, width: u16, palette: &Palette) -> Vec<ratatui::text::Line<'static>> {
        crate::pages::memory_render::page_lines(self, width, palette)
    }
}

pub fn disabled_message() -> &'static str {
    MEMORY_DISABLED_MESSAGE
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}
