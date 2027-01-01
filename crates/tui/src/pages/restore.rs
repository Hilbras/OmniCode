//! `/restore` selector: recorded turns, changed files and `[y/N]` confirm.

use omnicode_sdk::history::{FileEntry, FileOp, HistoryStore, TurnRecord};

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::AppState;
use crate::theme::Palette;

pub struct RestorePage {
    pub turns: Vec<TurnRecord>,
    pub selected: usize,
    pub confirm: bool,
    pub error: Option<String>,
}

impl RestorePage {
    /// Load history turns for the active session; `Ok(None)` means there is
    /// no active session or no recorded turns.
    pub fn load(state: &AppState) -> Result<Option<Self>, String> {
        let Some(session_id) = state.session_id.as_deref() else {
            return Ok(None);
        };
        let turns = HistoryStore::for_session(&state.home, session_id)
            .read_turns()
            .map_err(|error| error.to_string())?;
        if turns.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self {
            turns,
            selected: 0,
            confirm: false,
            error: None,
        }))
    }

    pub fn selected_turn(&self) -> Option<&TurnRecord> {
        self.turns.get(self.selected)
    }

    fn handle_confirm(&mut self, ev: &KeyEvent) -> Option<PageAction> {
        if !self.confirm {
            return None;
        }
        match ev.printable() {
            Some('y') | Some('Y') => {
                self.confirm = false;
                self.selected_turn().map(|turn| PageAction::RestoreTurn {
                    turn: turn.turn_seq,
                })
            }
            Some('n') | Some('N') => {
                self.confirm = false;
                Some(PageAction::Continue)
            }
            _ if ev.code == KeyCode::Escape => {
                self.confirm = false;
                Some(PageAction::Continue)
            }
            _ => Some(PageAction::Continue),
        }
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
        if let Some(action) = self.handle_confirm(ev) {
            return action;
        }
        match ev.code {
            KeyCode::Escape => PageAction::Close,
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < self.turns.len() {
                    self.selected += 1;
                }
                PageAction::Continue
            }
            KeyCode::Enter => {
                if self.selected_turn().is_some() {
                    self.confirm = true;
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
                    if self.selected + 1 < self.turns.len() {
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
                Span::styled(" Restore Files", palette.bold(palette.primary)),
                Span::styled(
                    format!(" ({})", self.turns.len()),
                    palette.fg(palette.text_dim),
                ),
                Span::styled(
                    "  ↑↓ navigate · Enter restore · Esc close",
                    palette.fg(palette.text_dim),
                ),
            ]),
            Line::from(""),
        ];
        if let Some(error) = &self.error {
            lines.push(Line::from(Span::styled(
                format!("  {error}"),
                palette.fg(palette.error),
            )));
        }
        for (index, turn) in self.turns.iter().enumerate() {
            let selected = index == self.selected;
            let pointer = if selected { "❯" } else { " " };
            lines.push(Line::from(vec![
                Span::styled(format!("  {pointer} "), palette.bold(palette.primary)),
                Span::styled(
                    format!("Turn {}", turn.turn_seq),
                    if selected {
                        palette.bold(palette.primary)
                    } else {
                        palette.fg(palette.text)
                    },
                ),
                Span::styled(
                    format!(
                        "  · {} file{}",
                        turn.files.len(),
                        if turn.files.len() == 1 { "" } else { "s" }
                    ),
                    palette.fg(palette.text_muted),
                ),
            ]));
            if selected {
                for file in &turn.files {
                    lines.push(Line::from(vec![
                        Span::raw("      "),
                        Span::styled(
                            format!("{} ", op_symbol(file.op)),
                            palette.fg(op_color(file.op, palette)),
                        ),
                        Span::styled(file.path.clone(), palette.fg(palette.text_dim)),
                    ]));
                }
            }
        }
        lines.push(Line::from(""));
        if self.confirm
            && let Some(turn) = self.selected_turn()
        {
            lines.push(Line::from(Span::styled(
                format!(
                    "  Restore turn {} ({} file{})? [y/N]",
                    turn.turn_seq,
                    turn.files.len(),
                    if turn.files.len() == 1 { "" } else { "s" }
                ),
                palette.bold(palette.warning),
            )));
        }
        lines.push(Line::from(Span::styled(
            "─".repeat(60),
            palette.fg(palette.primary),
        )));
        lines
    }
}

fn op_symbol(op: FileOp) -> &'static str {
    match op {
        FileOp::Added => "+",
        FileOp::Modified => "~",
        FileOp::Deleted => "-",
    }
}

fn op_color(op: FileOp, palette: &Palette) -> ratatui::style::Color {
    match op {
        FileOp::Added => palette.success,
        FileOp::Modified => palette.warning,
        FileOp::Deleted => palette.error,
    }
}

pub fn op_list(files: &[FileEntry]) -> String {
    files
        .iter()
        .map(|file| format!("{} {}", op_symbol(file.op), file.path))
        .collect::<Vec<_>>()
        .join("\n")
}
