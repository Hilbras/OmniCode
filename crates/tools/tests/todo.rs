//! TodoList tool acceptance tests: old schema, query/write/clear copy,
//! durable `todo_updated` side-channel note, and facts-backed reads.

use std::sync::Arc;

use omnicode_tools::builtins::todo::{
    TODO_LIST_TOOL_NAME, TodoItem, TodoStatus, WRITE_REMINDER, render_todo_list,
};
use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::json;

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

fn ctx_with(todos: serde_json::Value) -> ToolContext {
    let dir = tempfile::tempdir().unwrap();
    let mut ctx = ToolContext::new(dir.path());
    ctx.facts.insert("todos".into(), todos);
    ctx
}

#[tokio::test]
async fn todo_list_is_registered_with_legacy_aliases() {
    let r = registry();
    for name in ["TodoList", "todo_list", "todolist", "TodoRead", "TodoWrite"] {
        let entry = r.resolve(name).unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(entry.meta.name, TODO_LIST_TOOL_NAME);
    }
    let entry = r.resolve("TodoList").unwrap();
    assert!(entry.meta.description.contains("**When to use:**"));
    assert!(entry.meta.description.contains("**Avoid churn:**"));
    assert_eq!(entry.meta.side_effect, omnicode_tools::SideEffect::Session);
}

#[tokio::test]
async fn schema_rejects_invalid_status_and_title() {
    let r = registry();
    let sched = Scheduler::new();
    let dir = tempfile::tempdir().unwrap();
    let ctx = ToolContext::new(dir.path());
    let bad_status = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "TodoList".into(),
                args: json!({"todos": [{"title": "x", "status": "wip"}]}),
            },
            &ctx,
        )
        .await;
    assert!(bad_status.is_error);
    let empty_title = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "2".into(),
                name: "TodoList".into(),
                args: json!({"todos": [{"title": "", "status": "pending"}]}),
            },
            &ctx,
        )
        .await;
    assert!(empty_title.is_error);
    let unknown_field = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "3".into(),
                name: "TodoList".into(),
                args: json!({"nope": true}),
            },
            &ctx,
        )
        .await;
    assert!(unknown_field.is_error);
}

#[tokio::test]
async fn query_mode_renders_current_list_without_note() {
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ctx_with(json!([{"title": "existing", "status": "in_progress"}]));
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "q".into(),
                name: "TodoList".into(),
                args: json!({}),
            },
            &ctx,
        )
        .await;
    assert!(!res.is_error);
    assert!(
        res.content.starts_with("Current todo list:"),
        "{}",
        res.content
    );
    assert!(
        res.content.contains("  [in_progress] existing"),
        "{}",
        res.content
    );
    assert!(res.note.is_none(), "query must not write");
    // Empty list query.
    let empty = ctx_with(json!([]));
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "q2".into(),
                name: "TodoList".into(),
                args: json!({}),
            },
            &empty,
        )
        .await;
    assert_eq!(res.content, "Todo list is empty.");
}

#[tokio::test]
async fn write_mode_replaces_list_returns_copy_and_reminder_with_note() {
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ctx_with(json!([]));
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "w".into(),
                name: "TodoList".into(),
                args: json!({"todos": [
                    {"title": "first", "status": "pending"},
                    {"title": "second", "status": "in_progress"}
                ]}),
            },
            &ctx,
        )
        .await;
    assert!(!res.is_error, "{}", res.content);
    assert!(
        res.content.starts_with("Todo list updated.\n"),
        "{}",
        res.content
    );
    assert!(
        res.content
            .contains("Current todo list:\n  [pending] first\n  [in_progress] second")
    );
    assert!(res.content.contains(WRITE_REMINDER), "{}", res.content);
    assert!(res.content.contains("exactly one task in_progress"));
    let note: serde_json::Value = serde_json::from_str(res.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["kind"], "todo_updated");
    assert_eq!(note["todos"][0]["title"], "first");
    assert_eq!(note["todos"][1]["status"], "in_progress");
    // Done renders with the enum marker, not "completed".
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "w2".into(),
                name: "TodoList".into(),
                args: json!({"todos": [{"title": "shipped", "status": "done"}]}),
            },
            &ctx,
        )
        .await;
    assert!(res.content.contains("[done] shipped"), "{}", res.content);
    assert!(!res.content.contains("[completed]"));
}

#[tokio::test]
async fn clear_mode_empties_without_reminder() {
    let r = registry();
    let sched = Scheduler::new();
    let ctx = ctx_with(json!([{"title": "x", "status": "pending"}]));
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "c".into(),
                name: "TodoList".into(),
                args: json!({"todos": []}),
            },
            &ctx,
        )
        .await;
    assert!(!res.is_error);
    assert_eq!(res.content, "Todo list cleared.");
    let note: serde_json::Value = serde_json::from_str(res.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["kind"], "todo_updated");
    assert_eq!(note["todos"], json!([]));
}

#[test]
fn read_todo_items_filters_malformed_and_render_helper() {
    use omnicode_tools::builtins::todo::read_todo_items;
    let raw = json!([
        {"title": "valid", "status": "done"},
        {"title": "missing status"},
        {"title": 123, "status": "pending"},
        "garbage"
    ]);
    assert_eq!(
        read_todo_items(&raw),
        vec![TodoItem {
            title: "valid".into(),
            status: TodoStatus::Done
        }]
    );
    assert_eq!(render_todo_list(&[]), "Todo list is empty.");
    assert_eq!(
        render_todo_list(&[TodoItem {
            title: "a".into(),
            status: TodoStatus::Pending
        }]),
        "Current todo list:\n  [pending] a"
    );
}
