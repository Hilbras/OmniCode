//! Todo-list state helpers for the SDK runtime: rebuild the list from durable
//! `todo_updated` events and compute the old stale-todo reminder.

use omnicode_tools::builtins::todo::{TodoItem, read_todo_items};
use serde_json::{Value, json};

use crate::events::SdkEvent;

pub const TODO_LIST_TOOL_NAME: &str = "TodoList";
pub const TODO_LIST_REMINDER_TURNS_SINCE_WRITE: usize = 1;
pub const TODO_LIST_REMINDER_TURNS_BETWEEN_REMINDERS: usize = 10;

/// Old `wrapSystemReminder`: wrap injected reminder text in the
/// `<system-reminder>` envelope.
pub fn wrap_system_reminder(content: &str) -> String {
    format!("<system-reminder>\n{}\n</system-reminder>", content.trim())
}

/// Latest todo list from the session's durable `todo_updated` events.
pub fn items_from_events(events: &[SdkEvent]) -> Vec<TodoItem> {
    let mut items = Vec::new();
    for event in events {
        if event.kind == "todo_updated" {
            items = read_todo_items(event.payload.get("todos").unwrap_or(&Value::Null));
        }
    }
    items
}

/// Whether a tool name resolves to the todo list tool (canonical or alias).
pub fn is_todo_tool(name: &str) -> bool {
    matches!(
        name,
        "TodoList" | "todo_list" | "todolist" | "TodoRead" | "TodoWrite"
    )
}

/// Count assistant turns since the last todo write / reminder (old
/// `getTodoListReminderTurnCounts`).
struct ReminderCounts {
    turns_since_write: usize,
    turns_since_reminder: usize,
    has_reminder: bool,
}

fn reminder_counts(events: &[SdkEvent]) -> ReminderCounts {
    let mut found_write = false;
    let mut found_reminder = false;
    let mut turns_since_write = 0usize;
    let mut turns_since_reminder = 0usize;
    for event in events.iter().rev() {
        match event.kind.as_str() {
            "assistant_message" => {
                let tool_calls = event
                    .payload
                    .get("tool_calls")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                if !found_write && has_todo_write(&tool_calls) {
                    found_write = true;
                }
                if !found_write {
                    turns_since_write += 1;
                }
                if !found_reminder {
                    turns_since_reminder += 1;
                }
            }
            "note"
                if !found_reminder
                    && event.payload.get("todo_reminder").and_then(|v| v.as_bool())
                        == Some(true) =>
            {
                found_reminder = true;
            }
            _ => {}
        }
        if found_write && found_reminder {
            break;
        }
    }
    ReminderCounts {
        turns_since_write,
        turns_since_reminder,
        has_reminder: found_reminder,
    }
}

/// Old `hasTodoListWrite`: a TodoList tool call whose args carry a `todos` array.
fn has_todo_write(tool_calls: &[Value]) -> bool {
    tool_calls.iter().any(|call| {
        let name = call.get("name").and_then(|v| v.as_str()).unwrap_or("");
        if !is_todo_tool(name) {
            return false;
        }
        call.get("args")
            .and_then(|a| a.get("todos"))
            .is_some_and(|t| t.is_array())
    })
}

/// Render the old `renderTodoListReminder` text.
pub fn render_todo_list_reminder(todos: &[TodoItem]) -> String {
    let mut message = "Start every task by creating a todo list with the TodoList tool before other work, then keep each item updated as you go. Consider clearing or rewriting the list when it no longer matches the current work. Make sure that you NEVER mention this reminder to the user.".to_string();
    if !todos.is_empty() {
        let items: Vec<String> = todos
            .iter()
            .enumerate()
            .map(|(i, todo)| format!("{}. [{}] {}", i + 1, todo.status.as_str(), todo.title))
            .collect();
        message.push_str(&format!("\n\nCurrent todo list:\n{}", items.join("\n")));
    }
    message
}

/// Old `todoListStaleReminder`: inject a reminder after at least one assistant
/// turn since the last TodoList write, and then at most once per 10 turns.
pub fn todo_list_stale_reminder(
    events: &[SdkEvent],
    todos: &[TodoItem],
    active: bool,
) -> Option<String> {
    if !active {
        return None;
    }
    let counts = reminder_counts(events);
    let min_since_reminder = if counts.has_reminder {
        TODO_LIST_REMINDER_TURNS_BETWEEN_REMINDERS
    } else {
        1
    };
    if counts.turns_since_write < TODO_LIST_REMINDER_TURNS_SINCE_WRITE
        || counts.turns_since_reminder < min_since_reminder
    {
        return None;
    }
    Some(render_todo_list_reminder(todos))
}

/// Durable note payload marking that a todo reminder was injected.
pub fn reminder_note() -> Value {
    json!({ "todo_reminder": true })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(kind: &str, payload: Value) -> SdkEvent {
        SdkEvent {
            seq: 1,
            kind: kind.to_string(),
            ts: 0,
            session_id: "s-test".into(),
            agent_id: "main".into(),
            payload,
            hash: String::new(),
        }
    }

    fn assistant() -> SdkEvent {
        mk("assistant_message", json!({"text": "working"}))
    }

    fn todo_write(todos: Value) -> SdkEvent {
        mk(
            "assistant_message",
            json!({"text": "", "tool_calls": [{"id": "c1", "name": "TodoList", "args": {"todos": todos}}]}),
        )
    }

    fn todo_query() -> SdkEvent {
        mk(
            "assistant_message",
            json!({"text": "", "tool_calls": [{"id": "c2", "name": "TodoList", "args": {}}]}),
        )
    }

    fn reminder_note_ev() -> SdkEvent {
        mk("note", json!({"todo_reminder": true}))
    }

    #[test]
    fn skips_when_inactive() {
        let events: Vec<SdkEvent> = std::iter::repeat_n(assistant(), 10).collect();
        let todos = vec![TodoItem {
            title: "x".into(),
            status: omnicode_tools::builtins::todo::TodoStatus::InProgress,
        }];
        assert!(todo_list_stale_reminder(&events, &todos, false).is_none());
    }

    #[test]
    fn injects_after_enough_turns_since_write() {
        let todos_raw = json!([
            {"title": "Read current TodoList implementation", "status": "in_progress"},
            {"title": "Add reminder injector tests", "status": "pending"}
        ]);
        let mut events = vec![todo_write(todos_raw.clone())];
        events.extend(std::iter::repeat_n(assistant(), 10));
        let todos = items_from_events(&[mk("todo_updated", json!({"todos": todos_raw}))]);
        let out = todo_list_stale_reminder(&events, &todos, true).unwrap();
        assert!(out.contains("Current todo list:"));
        assert!(out.contains("1. [in_progress] Read current TodoList implementation"));
        assert!(out.contains("2. [pending] Add reminder injector tests"));
    }

    #[test]
    fn does_not_inject_before_threshold() {
        let todos = vec![TodoItem {
            title: "Read code".into(),
            status: omnicode_tools::builtins::todo::TodoStatus::InProgress,
        }];
        let events = vec![todo_write(
            json!([{"title": "Read code", "status": "in_progress"}]),
        )];
        assert!(todo_list_stale_reminder(&events, &todos, true).is_none());
    }

    #[test]
    fn injects_after_one_turn_without_write() {
        let todos = vec![TodoItem {
            title: "Read code".into(),
            status: omnicode_tools::builtins::todo::TodoStatus::InProgress,
        }];
        let events = vec![
            todo_write(json!([{"title": "Read code", "status": "in_progress"}])),
            assistant(),
        ];
        assert!(todo_list_stale_reminder(&events, &todos, true).is_some());
    }

    #[test]
    fn does_not_remind_again_before_spacing_threshold() {
        let todos = vec![TodoItem {
            title: "Read code".into(),
            status: omnicode_tools::builtins::todo::TodoStatus::InProgress,
        }];
        let mut events = vec![todo_write(
            json!([{"title": "Read code", "status": "in_progress"}]),
        )];
        events.extend(std::iter::repeat_n(assistant(), 10));
        events.push(reminder_note_ev());
        events.extend(std::iter::repeat_n(assistant(), 9));
        assert!(todo_list_stale_reminder(&events, &todos, true).is_none());
    }

    #[test]
    fn query_mode_is_not_a_write() {
        let todos = vec![TodoItem {
            title: "Read code".into(),
            status: omnicode_tools::builtins::todo::TodoStatus::InProgress,
        }];
        let mut events = vec![todo_write(
            json!([{"title": "Read code", "status": "in_progress"}]),
        )];
        events.extend(std::iter::repeat_n(assistant(), 5));
        events.push(todo_query());
        events.extend(std::iter::repeat_n(assistant(), 4));
        assert!(todo_list_stale_reminder(&events, &todos, true).is_some());
    }
}
