//! `/tasks` — task browser, detail/preview panes and agent activity viewer
//! (old `TasksBrowserApp` + `AgentActivityViewer`, spec 0020b).

use crate::agent_activity_viewer::AgentActivityViewer;
use crate::keys::{KeyCode, KeyEvent};
use crate::pages::PageAction;
use crate::schedule_rows::{ScheduleRow, schedule_rows};
use crate::state::AppState;
use crate::subagent_model::SubagentCard;
use crate::task_rows::{TaskRow, read_output_tail, task_rows};
use crate::theme::Palette;

const DETAIL_PREVIEW_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskFilter {
    All,
    Active,
}

impl TaskFilter {
    pub(crate) fn label(self) -> &'static str {
        match self {
            TaskFilter::All => "ALL",
            TaskFilter::Active => "ACTIVE",
        }
    }
}

pub struct TasksPage {
    pub rows: Vec<TaskRow>,
    pub filter: TaskFilter,
    pub selected: usize,
    pub detail: Option<(String, String)>,
    pub activity: Option<AgentActivityViewer>,
    pub subagents: Vec<SubagentCard>,
    pub schedule: Vec<ScheduleRow>,
    pub stop_confirm: Option<String>,
    pub notice: Option<String>,
}

impl TasksPage {
    pub fn new(rows: Vec<TaskRow>) -> Self {
        Self::with_schedule(rows, Vec::new(), Vec::new())
    }

    pub fn with_subagents(rows: Vec<TaskRow>, subagents: Vec<SubagentCard>) -> Self {
        Self::with_schedule(rows, subagents, Vec::new())
    }

    pub fn with_schedule(
        rows: Vec<TaskRow>,
        subagents: Vec<SubagentCard>,
        schedule: Vec<ScheduleRow>,
    ) -> Self {
        Self {
            rows,
            filter: TaskFilter::All,
            selected: 0,
            detail: None,
            activity: None,
            subagents,
            schedule,
            stop_confirm: None,
            notice: None,
        }
    }

    pub fn refresh(&mut self, state: &AppState, now_ms: i64) {
        let selected_id = self.selected_row().map(|r| r.id.clone());
        self.rows = task_rows(&state.home, state.session_id.as_deref(), now_ms);
        self.schedule = schedule_rows(&state.home, state.session_id.as_deref(), now_ms);
        if let Some(id) = selected_id {
            let visible = self.visible_ids();
            if let Some(index) = visible.iter().position(|v| v == &id) {
                self.selected = index;
            }
        }
        self.clamp_selection();
    }

    /// Old tasks browser only lists background tasks (`detached !== false`).
    pub(crate) fn visible_rows(&self) -> Vec<&TaskRow> {
        let mut rows: Vec<&TaskRow> = self
            .rows
            .iter()
            .filter(|row| row.detached)
            .filter(|row| match self.filter {
                TaskFilter::All => true,
                TaskFilter::Active => !is_terminal(&row.status),
            })
            .collect();
        rows.sort_by(|a, b| {
            let a_running = !is_terminal(&a.status);
            let b_running = !is_terminal(&b.status);
            b_running
                .cmp(&a_running)
                .then_with(|| a.started_at.cmp(&b.started_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        rows
    }

    fn visible_ids(&self) -> Vec<String> {
        self.visible_rows().iter().map(|r| r.id.clone()).collect()
    }

    fn selected_row(&self) -> Option<&TaskRow> {
        let rows = self.visible_rows();
        rows.get(self.selected).copied()
    }

    fn clamp_selection(&mut self) {
        let len = self.visible_rows().len();
        if len == 0 {
            self.selected = 0;
        } else if self.selected >= len {
            self.selected = len - 1;
        }
    }

    fn open_selected(&mut self) {
        let Some(row) = self.selected_row().cloned() else {
            return;
        };
        if row.kind == "agent" {
            let card = self.subagents.iter().find(|card| {
                card.agent_id == row.agent
                    || card.agent_id == row.id
                    || (!row.description.is_empty() && card.description == row.description)
            });
            if let Some(card) = card {
                self.activity = Some(AgentActivityViewer::new(card.clone()));
                return;
            }
        }
        let text = match &row.output_path {
            Some(path) => read_output_tail(path, DETAIL_PREVIEW_BYTES)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "[no output captured]".into()),
            None => "[no output captured]".into(),
        };
        self.detail = Some((row.id.clone(), text));
    }

    pub fn handle_key(&mut self, ev: &KeyEvent, state: &mut AppState) -> PageAction {
        if let Some(viewer) = self.activity.as_ref() {
            return match viewer.handle_key(ev, 20) {
                Some(true) => PageAction::Continue,
                Some(false) => {
                    self.activity = None;
                    PageAction::Continue
                }
                None => PageAction::Continue,
            };
        }
        if self.detail.is_some() {
            match ev.code {
                KeyCode::Escape | KeyCode::Enter => self.detail = None,
                _ => {
                    if matches!(ev.printable(), Some('q') | Some('Q')) {
                        self.detail = None;
                    }
                }
            }
            return PageAction::Continue;
        }
        if let Some(id) = self.stop_confirm.clone() {
            match ev.code {
                KeyCode::Escape => {
                    self.stop_confirm = None;
                    return PageAction::Continue;
                }
                _ => match ev.printable() {
                    Some('y') | Some('Y') => {
                        let stopped = state.session_id.clone().is_some_and(|session_id| {
                            omnicode_sdk::task_runtime::stop_session_task(
                                &state.home,
                                &session_id,
                                &state.config,
                                &id,
                                "Stopped from /tasks",
                            )
                        });
                        self.notice = Some(if stopped {
                            format!("Stopped {id}")
                        } else {
                            format!("Failed to stop {id}")
                        });
                        self.stop_confirm = None;
                        self.refresh(state, now_ms());
                    }
                    Some('n') | Some('N') => self.stop_confirm = None,
                    _ => {}
                },
            }
            return PageAction::Continue;
        }
        let visible_len = self.visible_rows().len();
        match ev.code {
            KeyCode::Escape => PageAction::Close,
            KeyCode::Tab => {
                self.filter = match self.filter {
                    TaskFilter::All => TaskFilter::Active,
                    TaskFilter::Active => TaskFilter::All,
                };
                self.selected = 0;
                self.clamp_selection();
                PageAction::Continue
            }
            KeyCode::Up => {
                self.selected = self.selected.saturating_sub(1);
                PageAction::Continue
            }
            KeyCode::Down => {
                if self.selected + 1 < visible_len {
                    self.selected += 1;
                }
                PageAction::Continue
            }
            KeyCode::Enter => {
                self.open_selected();
                PageAction::Continue
            }
            KeyCode::Char('q') | KeyCode::Char('Q') if !ev.ctrl && !ev.alt => PageAction::Close,
            _ => match ev.printable() {
                Some('k') => {
                    self.selected = self.selected.saturating_sub(1);
                    PageAction::Continue
                }
                Some('j') => {
                    if self.selected + 1 < visible_len {
                        self.selected += 1;
                    }
                    PageAction::Continue
                }
                Some('o') | Some('O') => {
                    self.open_selected();
                    PageAction::Continue
                }
                Some('s') | Some('S') => {
                    if let Some(row) = self.selected_row()
                        && !is_terminal(&row.status)
                    {
                        self.stop_confirm = Some(row.id.clone());
                    } else {
                        self.notice = Some(if self.selected_row().is_some() {
                            "Task is not running".to_string()
                        } else {
                            "No task selected".to_string()
                        });
                    }
                    PageAction::Continue
                }
                Some('r') | Some('R') => {
                    self.refresh(state, now_ms());
                    PageAction::Continue
                }
                _ => PageAction::Continue,
            },
        }
    }
}

pub(crate) fn is_terminal(status: &str) -> bool {
    matches!(
        status,
        "completed" | "failed" | "timed_out" | "killed" | "stopped"
    )
}

pub(crate) fn status_label(status: &str) -> &'static str {
    match status {
        "completed" => "completed",
        "failed" => "failed",
        "timed_out" => "timed out",
        "killed" => "killed",
        "stopped" => "stopped",
        _ => "running",
    }
}

pub(crate) fn status_style(status: &str, palette: &Palette) -> ratatui::style::Style {
    match status {
        "completed" => palette.fg(palette.text_dim),
        "failed" | "timed_out" | "killed" | "stopped" => palette.fg(palette.error),
        _ => palette.fg(palette.success),
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
