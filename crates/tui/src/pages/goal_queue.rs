//! `/goal next manage` — upcoming-goal queue manager (old
//! `GoalQueueManagerComponent` + `GoalQueueEditDialogComponent`).
//!
//! Keys: `↑↓` navigate · `Space` select then `↑↓` reorder · `E` edit · `D`
//! delete · `Esc` cancel. Edit dialog: type to change, Enter save, Esc cancel.

use std::path::PathBuf;

use ratatui::text::{Line, Span};

use omnicode_sdk::goal_queue::{self, UpcomingGoal};

use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::state::AppState;
use crate::theme::Palette;

#[derive(Debug, Clone)]
struct GoalEdit {
    id: String,
    value: String,
    error: Option<String>,
}

#[derive(Debug)]
pub struct GoalQueuePage {
    home: PathBuf,
    session_id: Option<String>,
    goals: Vec<UpcomingGoal>,
    selected: usize,
    page: usize,
    page_size: usize,
    moving_id: Option<String>,
    editing: Option<GoalEdit>,
    error: Option<String>,
}

impl GoalQueuePage {
    pub fn load(state: &AppState) -> Self {
        let mut page = Self {
            home: state.home.clone(),
            session_id: state.session_id.clone(),
            goals: Vec::new(),
            selected: 0,
            page: 0,
            page_size: 6,
            moving_id: None,
            editing: None,
            error: None,
        };
        page.reload();
        page
    }

    fn reload(&mut self) {
        let Some(session_id) = self.session_id.as_deref() else {
            self.goals.clear();
            return;
        };
        match goal_queue::read_queue(&self.home, session_id) {
            Ok(goals) => {
                self.goals = goals;
                self.error = None;
            }
            Err(err) => self.error = Some(err.message),
        }
        if self.selected >= self.goals.len() {
            self.selected = self.goals.len().saturating_sub(1);
        }
        self.page = (self.selected / self.page_size) * self.page_size;
    }

    fn selected_id(&self) -> Option<String> {
        self.goals.get(self.selected).map(|g| g.id.clone())
    }

    fn start_edit(&mut self) {
        let Some(goal) = self.goals.get(self.selected) else {
            return;
        };
        self.editing = Some(GoalEdit {
            id: goal.id.clone(),
            value: goal.objective.clone(),
            error: None,
        });
    }

    fn save_edit(&mut self) {
        let Some(edit) = self.editing.clone() else {
            return;
        };
        let Some(session_id) = self.session_id.as_deref() else {
            return;
        };
        match goal_queue::update_queue_item(&self.home, session_id, &edit.id, &edit.value) {
            Ok(goals) => {
                self.goals = goals;
                self.editing = None;
                self.error = None;
            }
            Err(err) => {
                if let Some(current) = self.editing.as_mut() {
                    current.error = Some(err.message);
                }
            }
        }
    }

    fn handle_edit_key(&mut self, ev: &KeyEvent) -> Option<PageAction> {
        let edit = self.editing.as_mut()?;
        match ev.code {
            KeyCode::Escape => {
                self.editing = None;
            }
            KeyCode::Enter => {
                self.save_edit();
            }
            KeyCode::Backspace => {
                edit.value.pop();
                edit.error = None;
            }
            _ => {
                if let Some(c) = ev.printable() {
                    edit.value.push(c);
                    edit.error = None;
                }
            }
        }
        Some(PageAction::Continue)
    }

    pub fn handle_key(&mut self, ev: &KeyEvent) -> PageAction {
        if self.editing.is_some() {
            return self.handle_edit_key(ev).unwrap_or(PageAction::Continue);
        }
        // While moving, arrows reorder; other keys fall through to the list.
        if self.moving_id.is_some() && matches!(ev.code, KeyCode::Up | KeyCode::Down) {
            let Some(id) = self.selected_id() else {
                return PageAction::Continue;
            };
            let Some(session_id) = self.session_id.as_deref() else {
                return PageAction::Continue;
            };
            let up = ev.code == KeyCode::Up;
            match goal_queue::move_queue_item(&self.home, session_id, &id, up) {
                Ok(goals) => {
                    self.goals = goals;
                    if let Some(index) = self.goals.iter().position(|g| g.id == id) {
                        self.selected = index;
                        self.page = (self.selected / self.page_size) * self.page_size;
                    }
                    self.error = None;
                }
                Err(err) => self.error = Some(err.message),
            }
            return PageAction::Continue;
        }
        match ev.code {
            KeyCode::Escape => {
                if self.moving_id.is_some() {
                    self.moving_id = None;
                    PageAction::Continue
                } else {
                    PageAction::Close
                }
            }
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                self.page = (self.selected / self.page_size) * self.page_size;
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < self.goals.len() {
                    self.selected += 1;
                }
                self.page = (self.selected / self.page_size) * self.page_size;
                PageAction::Continue
            }
            _ => match ev.printable() {
                Some(' ') => {
                    if self.moving_id.is_some() {
                        self.moving_id = None;
                    } else {
                        self.moving_id = self.selected_id();
                    }
                    PageAction::Continue
                }
                Some('e') | Some('E') => {
                    self.start_edit();
                    PageAction::Continue
                }
                Some('d') | Some('D') => {
                    if let Some(id) = self.selected_id()
                        && let Some(session_id) = self.session_id.as_deref()
                    {
                        match goal_queue::remove_queue_item(&self.home, session_id, &id) {
                            Ok(goals) => {
                                self.goals = goals;
                                self.error = None;
                                self.reload();
                            }
                            Err(err) => self.error = Some(err.message),
                        }
                    }
                    PageAction::Continue
                }
                _ => PageAction::Continue,
            },
        }
    }

    pub fn lines(&self, width: u16, palette: &Palette) -> Vec<Line<'static>> {
        let width = (width as usize).max(20);
        let rule = Line::from(Span::styled("─".repeat(width), palette.fg(palette.primary)));
        if let Some(edit) = &self.editing {
            let mut lines = vec![
                rule.clone(),
                Line::from(Span::styled(
                    " Edit upcoming goal",
                    palette.bold(palette.primary),
                )),
                Line::from(Span::styled(
                    format!(
                        " {}",
                        edit.error
                            .as_deref()
                            .unwrap_or("Update the queued objective.")
                    ),
                    palette.fg(if edit.error.is_some() {
                        palette.warning
                    } else {
                        palette.text_dim
                    }),
                )),
                Line::from(""),
            ];
            for row in crate::markdown::wrap_plain(&edit.value, width.saturating_sub(4).max(8)) {
                lines.push(Line::from(Span::styled(
                    format!("  {row}"),
                    palette.fg(palette.text),
                )));
            }
            lines.push(Line::from(Span::styled(
                "  Enter save · Esc cancel",
                palette.fg(palette.text_muted),
            )));
            lines.push(rule);
            return lines;
        }
        let hint = if self.moving_id.is_some() {
            "↑↓ reorder · Space done · E edit · D delete · Esc cancel"
        } else {
            "↑↓ navigate · Space select · E edit · D delete · Esc cancel"
        };
        let mut lines = vec![
            rule.clone(),
            Line::from(Span::styled(
                " Upcoming goals",
                palette.bold(palette.primary),
            )),
            Line::from(Span::styled(
                format!(" {hint}"),
                palette.fg(palette.text_muted),
            )),
            Line::from(""),
        ];
        if let Some(error) = &self.error {
            lines.push(Line::from(Span::styled(
                format!("  {error}"),
                palette.fg(palette.error),
            )));
        }
        if self.goals.is_empty() {
            lines.push(Line::from(Span::styled(
                "  No upcoming goals.",
                palette.fg(palette.text_muted),
            )));
        } else {
            let start = self.page.min(self.goals.len());
            let end = (start + self.page_size).min(self.goals.len());
            for i in start..end {
                let goal = &self.goals[i];
                let selected = i == self.selected;
                let moving = self.moving_id.as_deref() == Some(goal.id.as_str());
                let pointer = if selected { "❯" } else { " " };
                let label = format!("{}. {}", i + 1, goal.objective);
                let room = width.saturating_sub(5 + if moving { 10 } else { 0 });
                let clipped = clip(&crate::markdown::wrap_plain(&label, room.max(1))[0], room);
                let mut spans = vec![
                    Span::styled(
                        format!("  {pointer} "),
                        if selected {
                            palette.bold(palette.primary)
                        } else {
                            palette.fg(palette.text_dim)
                        },
                    ),
                    Span::styled(
                        clipped,
                        if selected {
                            palette.bold(palette.primary)
                        } else {
                            palette.fg(palette.text)
                        },
                    ),
                ];
                if moving {
                    spans.push(Span::styled(
                        "  selected".to_string(),
                        palette.fg(palette.success),
                    ));
                }
                lines.push(Line::from(spans));
            }
            let below = self.goals.len().saturating_sub(end);
            if below > 0 {
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    format!(" ▼ {below} more"),
                    palette.fg(palette.text_muted),
                )));
            }
        }
        lines.push(Line::from(""));
        lines.push(rule);
        lines
    }
}

fn clip(text: &str, width: usize) -> String {
    if crate::markdown::display_width(text) <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0usize;
    for ch in text.chars() {
        let w = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + w + 1 > width {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
}
