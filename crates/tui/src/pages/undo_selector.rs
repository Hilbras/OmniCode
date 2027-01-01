//! Esc Esc idle undo selector (spec 0028b): pick a prompt and undo it together
//! with later turns in the active context.

use omnicode_sdk::MAIN_AGENT;

use ratatui::text::{Line, Span};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::AppState;
use crate::theme::Palette;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoPromptRow {
    pub preview: String,
}

pub struct UndoSelectorPage {
    pub rows: Vec<UndoPromptRow>,
    pub selected: usize,
}

impl UndoSelectorPage {
    /// Undoable user prompts since the last undo/compaction; `Ok(None)` when
    /// there is no session or no undoable prompt.
    pub fn load(state: &AppState) -> Result<Option<Self>, String> {
        let Some(session_id) = state.session_id.as_deref() else {
            return Ok(None);
        };
        let Some(store) = state.store() else {
            return Err("Cannot open the session store.".into());
        };
        let records = store
            .records(session_id, MAIN_AGENT)
            .map_err(|error| error.to_string())?;
        let mut prompts: Vec<String> = Vec::new();
        for record in records {
            match record.kind.as_str() {
                "prompt_submitted" => {
                    if record
                        .payload
                        .get("hidden")
                        .and_then(|value| value.as_bool())
                        == Some(true)
                    {
                        continue;
                    }
                    if let Some(text) = record.payload.get("text").and_then(|value| value.as_str())
                        && !text.trim().is_empty()
                    {
                        prompts.push(text.trim().to_string());
                    }
                }
                "session_undone" | "compaction_applied" => prompts.clear(),
                _ => {}
            }
        }
        if prompts.is_empty() {
            return Ok(None);
        }
        let rows = prompts
            .into_iter()
            .map(|text| UndoPromptRow {
                preview: preview_prompt(&text),
            })
            .collect();
        Ok(Some(Self { rows, selected: 0 }))
    }

    pub fn selected_row(&self) -> Option<&UndoPromptRow> {
        self.rows.get(self.selected)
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
            KeyCode::Enter => {
                if self.rows.is_empty() {
                    PageAction::Close
                } else {
                    PageAction::UndoPrompt {
                        count: self.rows.len() - self.selected,
                    }
                }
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
                Span::styled(" Undo", palette.bold(palette.primary)),
                Span::styled(
                    "  select a prompt to undo with later turns · ↑↓ · Enter · Esc cancel",
                    palette.fg(palette.text_dim),
                ),
            ]),
            Line::from(""),
        ];
        for (index, row) in self.rows.iter().enumerate() {
            let selected = index == self.selected;
            let pointer = if selected { "❯" } else { " " };
            let count = self.rows.len() - index;
            let turns = if count == 1 {
                "1 turn".to_string()
            } else {
                format!("{count} turns")
            };
            lines.push(Line::from(vec![
                Span::styled(format!("  {pointer} "), palette.bold(palette.primary)),
                Span::styled(format!("{} ", index + 1), palette.fg(palette.text_muted)),
                Span::styled(
                    row.preview.clone(),
                    if selected {
                        palette.bold(palette.primary)
                    } else {
                        palette.fg(palette.text)
                    },
                ),
                Span::styled(format!("  ({turns})"), palette.fg(palette.text_muted)),
            ]));
        }
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "─".repeat(60),
            palette.fg(palette.primary),
        )));
        lines
    }
}

fn preview_prompt(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= 84 {
        flat
    } else {
        let mut out: String = flat.chars().take(83).collect();
        out.push('…');
        out
    }
}
