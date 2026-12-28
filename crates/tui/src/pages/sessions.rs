//! `/sessions` — interactive session picker (old `SessionPickerComponent`):
//! type-to-search, Ctrl+A cwd/all scope, Ctrl+X delete with `[y/N]`,
//! Enter selects a session for resume.

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;

/// One session row shown in the picker.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRow {
    pub id: String,
    pub title: String,
    pub work_dir: String,
    pub updated_ms: i64,
    pub last_prompt: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DeletePhase {
    Confirm,
    Deleting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DeleteState {
    id: String,
    title: String,
    phase: DeletePhase,
}

/// Session picker page state.
pub struct SessionsPage {
    pub all: Vec<SessionRow>,
    pub current_id: String,
    pub work_dir: String,
    pub scope_all: bool,
    pub query: String,
    pub selected: usize,
    pub max_visible: usize,
    delete: Option<DeleteState>,
}

impl SessionsPage {
    pub fn new(all: Vec<SessionRow>, current_id: String, work_dir: String) -> Self {
        Self {
            all,
            current_id,
            work_dir,
            scope_all: false,
            query: String::new(),
            selected: 0,
            max_visible: 4,
            delete: None,
        }
    }

    /// Rows in the current scope (cwd unless toggled to all).
    pub fn scoped(&self) -> Vec<&SessionRow> {
        self.all
            .iter()
            .filter(|row| self.scope_all || row.work_dir == self.work_dir)
            .collect()
    }

    /// Rows matching the query, best matches first (old `fuzzyFilter` over the
    /// title/id text).
    pub fn matched(&self) -> Vec<&SessionRow> {
        let scope = self.scoped();
        if self.query.trim().is_empty() {
            return scope;
        }
        let tokens: Vec<String> = self
            .query
            .to_lowercase()
            .split_whitespace()
            .map(str::to_string)
            .collect();
        let mut scored: Vec<(i64, usize, &SessionRow)> = scope
            .into_iter()
            .enumerate()
            .filter_map(|(idx, row)| {
                let text = if row.title.trim().is_empty() {
                    row.id.clone()
                } else {
                    row.title.clone()
                };
                let mut total = 0i64;
                for token in &tokens {
                    total += crate::pages::widgets::fuzzy_match(token, &text)?;
                }
                Some((total, idx, row))
            })
            .collect();
        scored.sort_by_key(|(score, idx, _)| (*score, *idx));
        scored.into_iter().map(|(_, _, row)| row).collect()
    }

    pub fn selected_row(&self) -> Option<SessionRow> {
        self.matched().get(self.selected).map(|r| (*r).clone())
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
        if self.delete.is_some() {
            return self.handle_delete_key(ev);
        }
        if ev.is_ctrl('a') {
            self.scope_all = !self.scope_all;
            self.query.clear();
            self.selected = 0;
            return PageAction::Continue;
        }
        if ev.is_ctrl('x') {
            if let Some(row) = self.selected_row() {
                self.delete = Some(DeleteState {
                    id: row.id,
                    title: row.title,
                    phase: DeletePhase::Confirm,
                });
            }
            return PageAction::Continue;
        }
        match ev.code {
            KeyCode::Escape => {
                if self.query.is_empty() {
                    PageAction::Close
                } else {
                    self.query.clear();
                    self.selected = 0;
                    PageAction::Continue
                }
            }
            KeyCode::Enter => match self.selected_row() {
                Some(row) => PageAction::SessionSelect(row.id),
                None => PageAction::Continue,
            },
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                PageAction::Continue
            }
            KeyCode::Down => {
                self.move_down();
                PageAction::Continue
            }
            KeyCode::PageUp => {
                self.selected = self.selected.saturating_sub(self.max_visible);
                PageAction::Continue
            }
            KeyCode::PageDown => {
                for _ in 0..self.max_visible {
                    self.move_down();
                }
                PageAction::Continue
            }
            KeyCode::Backspace => {
                if !self.query.is_empty() {
                    self.query.pop();
                    self.selected = 0;
                }
                PageAction::Continue
            }
            _ => {
                if let Some(c) = ev.printable() {
                    self.query.push(c);
                    self.selected = 0;
                }
                PageAction::Continue
            }
        }
    }

    fn move_down(&mut self) {
        let len = self.matched().len();
        if self.selected + 1 < len {
            self.selected += 1;
        }
    }

    fn handle_delete_key(&mut self, ev: &KeyEvent) -> PageAction {
        let Some(state) = self.delete.clone() else {
            return PageAction::Continue;
        };
        if matches!(state.phase, DeletePhase::Deleting) {
            return PageAction::Continue;
        }
        let c = ev.printable();
        if ev.code == KeyCode::Escape || matches!(c, Some('n' | 'N')) {
            self.delete = None;
            return PageAction::Continue;
        }
        if matches!(c, Some('y' | 'Y')) {
            self.delete = Some(DeleteState {
                id: state.id.clone(),
                title: state.title,
                phase: DeletePhase::Deleting,
            });
            return PageAction::SessionDelete(state.id);
        }
        PageAction::Continue
    }

    /// Called by the app after a delete request settles (success or failure).
    pub fn finish_delete(&mut self, deleted_id: &str, ok: bool, all: Vec<SessionRow>) {
        self.all = all;
        let len = self.matched().len();
        if self.selected >= len {
            self.selected = len.saturating_sub(1);
        }
        if let Some(state) = &self.delete
            && (state.id == deleted_id || ok)
        {
            self.delete = None;
        }
    }

    pub fn delete_state(&self) -> Option<(&str, &str, bool)> {
        self.delete.as_ref().map(|d| {
            (
                d.id.as_str(),
                d.title.as_str(),
                d.phase == DeletePhase::Deleting,
            )
        })
    }
}

/// Build picker rows from the session store (work dirs, last prompts, updated time).
pub(crate) fn load_rows(state: &crate::state::AppState) -> Vec<SessionRow> {
    use crate::pages::sessions_time::rfc3339_to_ms;
    let Some(store) = state.store() else {
        return Vec::new();
    };
    let Ok(list) = store.list() else {
        return Vec::new();
    };
    list.into_iter()
        .map(|meta| SessionRow {
            id: meta.id,
            title: meta.title,
            work_dir: meta.work_dir,
            updated_ms: rfc3339_to_ms(&meta.updated_at),
            last_prompt: meta.last_prompt,
        })
        .collect()
}

pub(crate) use crate::pages::sessions_replay::replay_events;
