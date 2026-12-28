//! `/tasks` page tests (spec 0020b).

use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_ctrl, key_enter, key_escape};
use omnicode_tui::state::AppState;

fn render(app: &mut App) -> String {
    app.render_lines(100, 30)
        .iter()
        .map(|line| {
            let mut text = String::new();
            for span in &line.spans {
                text.push_str(&span.content);
            }
            text.push('\n');
            text
        })
        .collect()
}

fn write_task(home: &std::path::Path, id: &str, status: &str, desc: &str, log: &str) -> String {
    let dir = home.join("sessions/s-1/tasks");
    std::fs::create_dir_all(&dir).unwrap();
    let log_path = dir.join(format!("{id}.log"));
    std::fs::write(&log_path, log).unwrap();
    let record = serde_json::json!({
        "id": id,
        "session": "s-1",
        "agent": "main",
        "kind": "process",
        "status": status,
        "description": desc,
        "started_at": 1_000,
        "ended_at": if status == "running" { serde_json::Value::Null } else { serde_json::json!(2_500) },
        "exit_code": if status == "completed" { serde_json::json!(0) } else { serde_json::Value::Null },
        "output_path": log_path.display().to_string(),
        "command": "echo hi",
        "detached": true
    });
    std::fs::write(dir.join(format!("{id}.json")), record.to_string()).unwrap();
    log_path.display().to_string()
}

#[test]
fn tasks_page_lists_tasks_and_opens_output_detail() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_task(
        &home,
        "task-1",
        "completed",
        "build project",
        "BUILD OK\nline two\n",
    );
    write_task(&home, "task-2", "failed", "run tests", "FAILED TEST\n");
    let mut app = App::new(AppState::load(home, work));
    app.state.session_id = Some("s-1".into());
    app.handle_key(&key_enter()); // trust
    for ch in "/tasks".chars() {
        app.handle_key(&key_char(ch));
    }
    app.handle_key(&key_enter());
    assert!(app.page.is_some(), "tasks page should open");
    let lines = render(&mut app);
    assert!(lines.contains("TASK BROWSER"), "{lines}");
    assert!(lines.contains("filter=ALL"), "{lines}");
    assert!(lines.contains("2 total"), "{lines}");
    assert!(lines.contains("Tasks [ALL]"), "{lines}");
    assert!(lines.contains("task-1"), "{lines}");
    assert!(lines.contains("build project"), "{lines}");
    assert!(lines.contains("task-2"), "{lines}");
    assert!(lines.contains("run tests"), "{lines}");
    assert!(lines.contains("Preview Output"), "{lines}");
    assert!(lines.contains("BUILD OK"), "{lines}");

    // Enter opens the output detail; Esc returns to the list; Esc closes.
    app.handle_key(&key_enter());
    let detail = render(&mut app);
    assert!(detail.contains("Task task-1 output"), "{detail}");
    assert!(detail.contains("BUILD OK"), "{detail}");
    assert!(detail.contains("line two"), "{detail}");
    app.handle_key(&key_escape());
    let list = render(&mut app);
    assert!(list.contains("TASK BROWSER"), "{list}");
    app.handle_key(&key_escape());
    assert!(app.page.is_none());
}

#[test]
fn tasks_page_empty_and_slash_command_registered() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter());
    for ch in "/tasks".chars() {
        app.handle_key(&key_char(ch));
    }
    app.handle_key(&key_enter());
    let lines = render(&mut app);
    assert!(lines.contains("TASK BROWSER"), "{lines}");
    assert!(lines.contains("0 total"), "{lines}");
    assert!(lines.contains("Tasks [ALL]"), "{lines}");
    assert!(
        lines.contains("No background tasks in this session."),
        "{lines}"
    );
    let cmd = omnicode_tui::commands::find("tasks").expect("tasks command");
    assert_eq!(cmd.name, "tasks");
}

#[test]
fn ctrl_b_backgrounds_running_shell_command() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let mut app = App::new(AppState::load(home.clone(), work));
    app.handle_key(&key_enter()); // trust
    app.handle_key(&key_char('!'));
    for c in "sleep 2".chars() {
        app.handle_key(&key_char(c));
    }
    app.handle_key(&key_enter());
    assert!(app.active_shell.is_some(), "shell started");
    let session = app.state.session_id.clone().expect("session created");
    app.handle_key(&key_ctrl('b'));
    assert!(app.active_shell.is_none(), "shell moved to background");
    let record_path = home
        .join("sessions")
        .join(&session)
        .join("tasks")
        .join("task-1.json");
    let mut detached = false;
    for _ in 0..100 {
        if let Ok(text) = std::fs::read_to_string(&record_path)
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
            && value["detached"] == true
        {
            detached = true;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(detached, "task record should be marked detached");
    let notice = app
        .transcript
        .iter()
        .any(|item| item.text.contains("Backgrounded task-1"));
    assert!(
        notice,
        "background transition notice shown: {:?}",
        app.transcript
    );
    let _ = omnicode_sdk::task_runtime::stop_session_task(
        &app.state.home,
        &session,
        &app.state.config,
        "task-1",
        "test cleanup",
    );
}
