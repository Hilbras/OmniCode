//! Todo selector + hidden-count formatting tests (old `todo-panel.test.ts`
//! `selectVisibleTodos` cases).

use omnicode_sdk::tools::builtins::todo::{TodoItem, TodoStatus};
use omnicode_tui::todo_panel::{HiddenCounts, format_hidden_counts, select_visible_todos};

fn t(title: &str, status: TodoStatus) -> TodoItem {
    TodoItem {
        title: title.into(),
        status,
    }
}

fn titles(rows: &[TodoItem]) -> Vec<&str> {
    rows.iter().map(|r| r.title.as_str()).collect()
}

#[test]
fn returns_all_items_when_count_le_5() {
    let todos = vec![
        t("a", TodoStatus::Done),
        t("b", TodoStatus::InProgress),
        t("c", TodoStatus::Pending),
    ];
    let v = select_visible_todos(&todos);
    assert_eq!(v.rows, todos);
    assert_eq!(v.hidden, 0);
}

#[test]
fn one_in_progress_shows_one_done_before_and_three_pending_after() {
    let todos = vec![
        t("d1", TodoStatus::Done),
        t("d2", TodoStatus::Done),
        t("d3", TodoStatus::Done),
        t("ip", TodoStatus::InProgress),
        t("p1", TodoStatus::Pending),
        t("p2", TodoStatus::Pending),
        t("p3", TodoStatus::Pending),
        t("p4", TodoStatus::Pending),
        t("p5", TodoStatus::Pending),
    ];
    let v = select_visible_todos(&todos);
    assert_eq!(titles(&v.rows), vec!["d3", "ip", "p1", "p2", "p3"]);
    assert_eq!(v.hidden, 4);
}

#[test]
fn expands_done_when_few_pending() {
    let todos = vec![
        t("d1", TodoStatus::Done),
        t("d2", TodoStatus::Done),
        t("d3", TodoStatus::Done),
        t("d4", TodoStatus::Done),
        t("d5", TodoStatus::Done),
        t("ip", TodoStatus::InProgress),
        t("p1", TodoStatus::Pending),
    ];
    let v = select_visible_todos(&todos);
    assert_eq!(titles(&v.rows), vec!["d3", "d4", "d5", "ip", "p1"]);
    assert_eq!(v.hidden, 2);
}

#[test]
fn all_pending_first_five_all_done_last_five() {
    let pending: Vec<TodoItem> = (0..8)
        .map(|i| t(&format!("p{i}"), TodoStatus::Pending))
        .collect();
    let v = select_visible_todos(&pending);
    assert_eq!(titles(&v.rows), vec!["p0", "p1", "p2", "p3", "p4"]);
    assert_eq!(v.hidden, 3);
    let done: Vec<TodoItem> = (0..8)
        .map(|i| t(&format!("d{i}"), TodoStatus::Done))
        .collect();
    let v = select_visible_todos(&done);
    assert_eq!(titles(&v.rows), vec!["d3", "d4", "d5", "d6", "d7"]);
    assert_eq!(v.hidden, 3);
}

#[test]
fn mixed_done_pending_without_in_progress_picks_one_done_four_pending() {
    let todos = vec![
        t("d1", TodoStatus::Done),
        t("d2", TodoStatus::Done),
        t("d3", TodoStatus::Done),
        t("p1", TodoStatus::Pending),
        t("p2", TodoStatus::Pending),
        t("p3", TodoStatus::Pending),
        t("p4", TodoStatus::Pending),
        t("p5", TodoStatus::Pending),
    ];
    let v = select_visible_todos(&todos);
    assert_eq!(titles(&v.rows), vec!["d3", "p1", "p2", "p3", "p4"]);
    assert_eq!(v.hidden, 3);
}

#[test]
fn multiple_in_progress_capped_at_max() {
    let todos = vec![
        t("ip1", TodoStatus::InProgress),
        t("ip2", TodoStatus::InProgress),
        t("ip3", TodoStatus::InProgress),
        t("p1", TodoStatus::Pending),
        t("p2", TodoStatus::Pending),
        t("p3", TodoStatus::Pending),
        t("p4", TodoStatus::Pending),
    ];
    let v = select_visible_todos(&todos);
    assert_eq!(titles(&v.rows), vec!["ip1", "ip2", "ip3", "p1", "p2"]);
    assert_eq!(v.hidden, 2);
}

#[test]
fn interleaved_no_in_progress_still_picks_max_items() {
    let todos = vec![
        t("p0", TodoStatus::Pending),
        t("d0", TodoStatus::Done),
        t("p1", TodoStatus::Pending),
        t("d1", TodoStatus::Done),
        t("p2", TodoStatus::Pending),
        t("d2", TodoStatus::Done),
        t("p3", TodoStatus::Pending),
    ];
    let v = select_visible_todos(&todos);
    assert_eq!(v.rows.len(), 5);
    assert_eq!(v.hidden, 2);
    assert_eq!(
        v.rows
            .iter()
            .filter(|r| r.status == TodoStatus::Pending)
            .count(),
        4
    );
    assert_eq!(
        v.rows
            .iter()
            .filter(|r| r.status == TodoStatus::Done)
            .count(),
        1
    );
}

#[test]
fn more_than_five_in_progress_keeps_earliest() {
    let todos: Vec<TodoItem> = (0..7)
        .map(|i| t(&format!("ip{i}"), TodoStatus::InProgress))
        .collect();
    let v = select_visible_todos(&todos);
    assert_eq!(titles(&v.rows), vec!["ip0", "ip1", "ip2", "ip3", "ip4"]);
    assert_eq!(v.hidden, 2);
    assert_eq!(v.hidden_counts.in_progress, 2);
    assert_eq!(format_hidden_counts(v.hidden_counts), "2 in progress");
}

#[test]
fn hidden_counts_formatting() {
    assert_eq!(
        format_hidden_counts(HiddenCounts {
            done: 3,
            in_progress: 1,
            pending: 3
        }),
        "3 done · 1 in progress · 3 pending"
    );
    assert_eq!(
        format_hidden_counts(HiddenCounts {
            done: 3,
            in_progress: 0,
            pending: 0
        }),
        "3 done"
    );
    assert_eq!(format_hidden_counts(HiddenCounts::default()), "");
}
