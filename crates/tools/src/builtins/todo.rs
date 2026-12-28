//! `TodoList` — structured per-session todo list (old `TodoListTool`).
//!
//! One tool with three modes selected by the optional `todos` argument:
//! - omitted → query (`Current todo list:` / `Todo list is empty.`)
//! - `[]` → clear (`Todo list cleared.`)
//! - `[...]` → replace (`Todo list updated.\n…` + the write reminder)
//!
//! The current list is read from `ctx.facts["todos"]` (the agent loop seeds
//! it from the session's durable `todo_updated` events). A write returns the
//! new list through `ToolResult.note` as `{"kind":"todo_updated","todos":[…]}`;
//! the agent loop then emits the durable `todo_updated` event.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::registry::Registry;

pub const TODO_LIST_TOOL_NAME: &str = "TodoList";

/// Old `todo-list.md` tool description.
pub const DESCRIPTION: &str = "Use this tool to maintain a structured TODO list as you work through a multi-step task. Use it proactively and often when progress tracking helps the current work. This is especially useful in long-running investigations and implementation tasks with several tool calls; in plan mode, write the plan to the plan file rather than tracking it here.

**When to use:**
- Multi-step tasks that span several tool calls
- Tracking investigation progress across a large codebase search
- Planning a sequence of edits before making them
- After receiving new multi-step instructions, capture the requirements as todos
- Before starting a tracked task, mark exactly one item as `in_progress`
- Immediately after finishing a tracked task, mark it `done`; do not batch completions at the end

**When NOT to use:**
- Single-shot answers that complete in one or two tool calls
- Trivial requests where tracking adds no clarity
- Purely conversational or informational replies

**Avoid churn:**
- Do not re-call this tool when nothing meaningful has changed since the last call — update the list only after real progress.
- When unsure of the current state, call query mode first (omit `todos`) to check the list before deciding what to update.
- If no available tool can move any task forward, tell the user where you are stuck instead of repeatedly re-ordering the same todos.

**How to use:**
- Call with `todos: [...]` to replace the full list. Statuses: pending / in_progress / done.
- Call with no `todos` argument to retrieve the current list without changing it.
- Call with `todos: []` to clear the list.
- Keep titles short and actionable (e.g. \"Read session-control.ts\", \"Add planMode flag to TurnManager\").
- Update statuses as you make progress.
- When work is underway, keep exactly one task `in_progress`.
- Only mark a task `done` when it is fully accomplished.
- Never mark a task `done` if tests are failing, implementation is partial, unresolved errors remain, or required files/dependencies could not be found.
- If you encounter a blocker, keep the blocked task `in_progress` or add a new pending task describing what must be resolved.";

/// Old `todo-list-write-reminder.md` appended to every write result.
pub const WRITE_REMINDER: &str = "Ensure that you continue to use the todo list to track progress. Mark tasks done immediately after finishing them, and keep exactly one task in_progress when work is underway.";

/// Old `TodoStatus` wire strings: `pending` | `in_progress` | `done`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TodoStatus {
    Pending,
    InProgress,
    Done,
}

impl TodoStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TodoStatus::Pending => "pending",
            TodoStatus::InProgress => "in_progress",
            TodoStatus::Done => "done",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "pending" => Some(TodoStatus::Pending),
            "in_progress" => Some(TodoStatus::InProgress),
            "done" => Some(TodoStatus::Done),
            _ => None,
        }
    }
}

/// One todo entry (`title`, `status`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TodoItem {
    pub title: String,
    pub status: TodoStatus,
}

/// Sanitize a JSON value into todo items, dropping malformed entries
/// (old `readTodoItems`: filters `isTodoItem` and copies `{title, status}`).
pub fn read_todo_items(raw: &Value) -> Vec<TodoItem> {
    let Some(items) = raw.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            let title = item.get("title")?.as_str()?;
            let status = TodoStatus::parse(item.get("status")?.as_str()?)?;
            Some(TodoItem {
                title: title.to_string(),
                status,
            })
        })
        .collect()
}

/// Old `renderTodoList(todos, title = 'Current todo list:')`.
pub fn render_todo_list(todos: &[TodoItem]) -> String {
    render_todo_list_titled(todos, "Current todo list:")
}

pub fn render_todo_list_titled(todos: &[TodoItem], title: &str) -> String {
    if todos.is_empty() {
        return "Todo list is empty.".to_string();
    }
    let lines: Vec<String> = todos
        .iter()
        .map(|todo| format!("  [{}] {}", todo.status.as_str(), todo.title))
        .collect();
    format!("{title}\n{}", lines.join("\n"))
}

/// Validate a `todos` argument array: every entry needs a non-empty `title`
/// and a `pending|in_progress|done` status.
fn validate_todos(value: &Value) -> Option<Vec<TodoItem>> {
    let items = value.as_array()?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let obj = item.as_object()?;
        let title = obj.get("title")?.as_str()?;
        if title.is_empty() {
            return None;
        }
        let status = TodoStatus::parse(obj.get("status")?.as_str()?)?;
        out.push(TodoItem {
            title: title.to_string(),
            status,
        });
    }
    Some(out)
}

pub struct TodoListTool {
    meta: ToolMeta,
}

impl Default for TodoListTool {
    fn default() -> Self {
        Self::new()
    }
}

impl TodoListTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            TODO_LIST_TOOL_NAME,
            DESCRIPTION,
            json!({
                "type": "object",
                "additionalProperties": false,
                "properties": {
                    "todos": {
                        "type": "array",
                        "description": "The updated todo list. Omit to read the current todo list without making changes. Pass an empty array to clear the list.",
                        "items": {
                            "type": "object",
                            "properties": {
                                "title": {"type": "string", "description": "Short, actionable title for the todo."},
                                "status": {
                                    "type": "string",
                                    "enum": ["pending", "in_progress", "done"],
                                    "description": "Current status of the todo."
                                }
                            },
                            "required": ["title", "status"]
                        }
                    }
                }
            }),
        );
        // Keep the old `TodoRead` / `TodoWrite` names resolving to this tool so
        // existing sessions and models trained on either spelling work.
        meta.aliases = vec![
            "todo_list".into(),
            "todolist".into(),
            "TodoRead".into(),
            "TodoWrite".into(),
            "todo_read".into(),
            "todo_write".into(),
            "todoread".into(),
            "todowrite".into(),
        ];
        meta.side_effect = SideEffect::Session;
        meta.concurrent_safe = true;
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(TodoListTool::new()));
}

#[async_trait]
impl Tool for TodoListTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    fn validate(&self, args: &Value) -> Vec<String> {
        let mut issues = crate::schema::validate_against(&self.meta.parameters, args);
        if let Some(todos) = args.get("todos")
            && todos.is_array()
            && validate_todos(todos).is_none()
        {
            issues.push(
                "field 'todos' items must be {title: non-empty string, status: pending|in_progress|done}"
                    .to_string(),
            );
        }
        issues
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let current = ctx
            .facts
            .get("todos")
            .map(read_todo_items)
            .unwrap_or_default();
        let Some(raw) = args.get("todos") else {
            return ToolResult::ok(render_todo_list(&current));
        };
        let Some(next) = validate_todos(raw) else {
            return ToolResult::err(
                "invalid todos: each item needs a non-empty title and status pending|in_progress|done",
            );
        };
        let note = json!({
            "kind": "todo_updated",
            "todos": next.iter().map(|t| json!({"title": t.title, "status": t.status.as_str()})).collect::<Vec<_>>(),
        })
        .to_string();
        if next.is_empty() {
            let mut result = ToolResult::ok("Todo list cleared.");
            result.note = Some(note);
            return result;
        }
        let output = format!(
            "Todo list updated.\n{}\n\n{}",
            render_todo_list(&next),
            WRITE_REMINDER
        );
        let mut result = ToolResult::ok(output);
        result.note = Some(note);
        result
    }
}
