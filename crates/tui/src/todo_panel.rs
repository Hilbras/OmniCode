//! Todo panel — live TODO list shown above the queue/editor (old `TodoPanelComponent`).
//!
//! Fed by durable `todo_updated` events (and scenario replay). Renders a border
//! line, a `Todo` header, up to `MAX_VISIBLE` rows, and a `+N more … · ctrl+t
//! to expand` footer. `Ctrl+T` toggles between the capped and full list when
//! the list overflows. All-done lists auto-clear when the turn ends.

use ratatui::text::{Line, Span};

pub use omnicode_sdk::todo::TODO_LIST_TOOL_NAME;
use omnicode_sdk::todo::wrap_system_reminder;
use omnicode_sdk::tools::builtins::todo::{TodoItem, TodoStatus};

use crate::theme::Palette;

pub const MAX_VISIBLE: usize = 5;

/// Selected visible rows + hidden counts (old `selectVisibleTodos`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleTodos {
    pub rows: Vec<TodoItem>,
    pub hidden: usize,
    pub hidden_counts: HiddenCounts,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct HiddenCounts {
    pub done: usize,
    pub in_progress: usize,
    pub pending: usize,
}

/// Pick which todos to render when the list exceeds [`MAX_VISIBLE`].
///
/// Strategy (old selector): include every `in_progress` item (capped at
/// [`MAX_VISIBLE`]); fill remaining slots with the earliest `pending` items
/// while reserving one slot for the latest `done` item when both kinds exist;
/// if one side has too few candidates, the other expands. Returned in the
/// original order.
pub fn select_visible_todos(todos: &[TodoItem]) -> VisibleTodos {
    if todos.len() <= MAX_VISIBLE {
        return VisibleTodos {
            rows: todos.to_vec(),
            hidden: 0,
            hidden_counts: HiddenCounts::default(),
        };
    }
    let mut in_progress: Vec<usize> = Vec::new();
    let mut pending: Vec<usize> = Vec::new();
    let mut done: Vec<usize> = Vec::new();
    for (i, todo) in todos.iter().enumerate() {
        match todo.status {
            TodoStatus::InProgress => in_progress.push(i),
            TodoStatus::Pending => pending.push(i),
            TodoStatus::Done => done.push(i),
        }
    }
    let mut picked = std::collections::BTreeSet::new();
    for i in in_progress.into_iter().take(MAX_VISIBLE) {
        picked.insert(i);
    }
    if picked.len() < MAX_VISIBLE {
        // Most recent done first; earliest pending first.
        let done_candidates: Vec<usize> = done.into_iter().rev().collect();
        let pending_candidates = pending;
        let remaining = MAX_VISIBLE - picked.len();
        let (done_count, pending_count) = if done_candidates.is_empty() {
            (0, remaining.min(pending_candidates.len()))
        } else if pending_candidates.is_empty() {
            (remaining.min(done_candidates.len()), 0)
        } else {
            let pc = (remaining - 1).min(pending_candidates.len());
            let dc = if pc < remaining - 1 {
                done_candidates.len().min(remaining - pc)
            } else {
                1
            };
            (dc, pc)
        };
        for &i in done_candidates.iter().take(done_count) {
            picked.insert(i);
        }
        for &i in pending_candidates.iter().take(pending_count) {
            picked.insert(i);
        }
    }
    let mut hidden_counts = HiddenCounts::default();
    for (i, todo) in todos.iter().enumerate() {
        if !picked.contains(&i) {
            match todo.status {
                TodoStatus::Done => hidden_counts.done += 1,
                TodoStatus::InProgress => hidden_counts.in_progress += 1,
                TodoStatus::Pending => hidden_counts.pending += 1,
            }
        }
    }
    let rows: Vec<TodoItem> = picked.into_iter().map(|i| todos[i].clone()).collect();
    VisibleTodos {
        hidden: todos.len() - rows.len(),
        rows,
        hidden_counts,
    }
}

/// Old `formatHiddenCounts`: `3 done · 1 in progress · 3 pending` (omit zero).
pub fn format_hidden_counts(counts: HiddenCounts) -> String {
    let mut parts = Vec::new();
    if counts.done > 0 {
        parts.push(format!("{} done", counts.done));
    }
    if counts.in_progress > 0 {
        parts.push(format!("{} in progress", counts.in_progress));
    }
    if counts.pending > 0 {
        parts.push(format!("{} pending", counts.pending));
    }
    parts.join(" · ")
}

impl crate::app::App {
    pub fn has_todo_overflow(&self) -> bool {
        self.todos.len() > MAX_VISIBLE
    }

    /// Replace the todo list (keeps expanded state, like old `setTodos`).
    pub fn set_todos(&mut self, todos: Vec<TodoItem>) {
        self.todos = todos;
    }

    pub fn clear_todos(&mut self) {
        self.todos.clear();
        self.todo_expanded = false;
    }

    pub fn toggle_todo_expanded(&mut self) {
        self.todo_expanded = !self.todo_expanded;
    }

    /// Old turn-end auto-clear: a list whose items are all `done` disappears
    /// when the turn ends.
    pub fn maybe_clear_finished_todos(&mut self) {
        if !self.todos.is_empty() && self.todos.iter().all(|t| t.status == TodoStatus::Done) {
            self.clear_todos();
        }
    }

    /// Ctrl+T expands/collapses an overflowing todo panel (old
    /// `onToggleTodoExpand`: no-op when the list fits). Returns `Some(redraw)`
    /// when the key was consumed.
    pub(crate) fn handle_todo_expand_key(&mut self, ev: &crate::keys::KeyEvent) -> Option<bool> {
        if !ev.is_ctrl('t') || self.page.is_some() || self.pending_approval.is_some() {
            return None;
        }
        if !self.has_todo_overflow() {
            return Some(false);
        }
        self.toggle_todo_expanded();
        Some(true)
    }

    /// Render the todo panel lines at `width` (inner width); empty when no
    /// todos. Old `TodoPanelComponent.render`.
    pub fn todo_lines(&self, width: usize, palette: &Palette) -> Vec<Line<'static>> {
        if self.todos.is_empty() || width == 0 {
            return Vec::new();
        }
        let mut lines: Vec<Line<'static>> = vec![
            Line::from(Span::styled("─".repeat(width), palette.fg(palette.border))),
            Line::from(Span::styled("  Todo", palette.bold(palette.primary))),
        ];
        if self.todo_expanded {
            for todo in &self.todos {
                lines.push(render_row(todo, palette));
            }
            if self.todos.len() > MAX_VISIBLE {
                lines.push(Line::from(Span::styled(
                    format!("  all {} items · ctrl+t to collapse", self.todos.len()),
                    palette.fg(palette.text_dim),
                )));
            }
        } else {
            let visible = select_visible_todos(&self.todos);
            for todo in &visible.rows {
                lines.push(render_row(todo, palette));
            }
            if visible.hidden > 0 {
                let distribution = format_hidden_counts(visible.hidden_counts);
                let suffix = if distribution.is_empty() {
                    String::new()
                } else {
                    format!(" ({distribution})")
                };
                lines.push(Line::from(Span::styled(
                    format!("  … +{} more{suffix} · ctrl+t to expand", visible.hidden),
                    palette.fg(palette.text_dim),
                )));
            }
        }
        lines
            .into_iter()
            .map(|line| clip_line(line, width))
            .collect()
    }
}

fn render_row(todo: &TodoItem, palette: &Palette) -> Line<'static> {
    use ratatui::style::Modifier;
    let (marker, marker_style, title_style) = match todo.status {
        TodoStatus::InProgress => (
            "●",
            palette.bold(palette.primary),
            palette.bold(palette.text),
        ),
        TodoStatus::Done => (
            "✓",
            palette.fg(palette.success),
            palette
                .fg(palette.text_dim)
                .add_modifier(Modifier::CROSSED_OUT),
        ),
        TodoStatus::Pending => ("○", palette.fg(palette.text_dim), palette.fg(palette.text)),
    };
    Line::from(vec![
        Span::raw("  "),
        Span::styled(marker, marker_style),
        Span::raw(" "),
        Span::styled(todo.title.clone(), title_style),
    ])
}

/// Clip a rendered line to `width` display columns (old `truncateToWidth`).
fn clip_line(line: Line<'static>, width: usize) -> Line<'static> {
    let mut out: Vec<Span<'static>> = Vec::new();
    let mut used = 0usize;
    for span in line.spans {
        let w = crate::markdown::display_width(&span.content);
        if used + w <= width {
            used += w;
            out.push(span);
        } else {
            let room = width.saturating_sub(used);
            let clipped = crate::pages::sessions_time::truncate_right(&span.content, room);
            out.push(Span::styled(clipped, span.style));
            break;
        }
    }
    Line::from(out)
}

/// Whether a tool name is the todo tool (`TodoList` / legacy names).
pub fn is_todo_tool(name: &str) -> bool {
    omnicode_sdk::todo::is_todo_tool(name)
}

#[allow(dead_code)]
pub fn system_reminder(content: &str) -> String {
    wrap_system_reminder(content)
}
