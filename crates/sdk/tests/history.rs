//! SDK file-history integration tests (spec 0023a): Write/Edit snapshots,
//! turn events/diff, history-backed RestoreFile, drift/force, feature flag and
//! optional export.

mod policy_support;

use std::fs;

use policy_support::{harness, serve, sse_text, sse_tool, write_config};

const KEY_ENV: &str = "OMNICODE_SDK_POLICY_KEY";

#[test]
fn write_edit_restore_events_diff_drift_and_export() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var(KEY_ENV, "sk-policy") };

    let (base, requests) = serve(vec![
        sse_tool(
            "c1",
            "Write",
            serde_json::json!({"path": "notes.txt", "content": "one\n"}),
        ),
        sse_text("written"),
        sse_tool("c2", "Read", serde_json::json!({"path": "notes.txt"})),
        sse_tool(
            "c3",
            "Edit",
            serde_json::json!({"path": "notes.txt", "old_string": "one", "new_string": "two"}),
        ),
        sse_text("edited"),
        sse_tool(
            "c4",
            "RestoreFile",
            serde_json::json!({"turn": 1, "force": true}),
        ),
        sse_text("restored"),
    ]);
    write_config(
        &home,
        &base,
        "yolo",
        "[experimental]\nfile_restore = true\n",
    );
    let harness = harness(&home, &work);
    let handle = harness.create_session("history").unwrap();

    let turn1 = handle.prompt("write notes").unwrap();
    assert_eq!(fs::read_to_string(work.join("notes.txt")).unwrap(), "one\n");
    assert!(
        turn1.events.iter().any(|e| e.kind == "file_changed"),
        "{:?}",
        turn1.events.iter().map(|e| &e.kind).collect::<Vec<_>>()
    );
    assert!(turn1.events.iter().any(|e| e.kind == "turn_diff"));

    let turn2 = handle.prompt("edit notes").unwrap();
    assert_eq!(fs::read_to_string(work.join("notes.txt")).unwrap(), "two\n");
    let turns = handle.history_turns().unwrap();
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0].turn_seq, 1);
    assert_eq!(turns[0].files[0].op, omnicode_sdk::history::FileOp::Added);
    assert_eq!(turns[1].turn_seq, 2);
    assert_eq!(
        turns[1].files[0].op,
        omnicode_sdk::history::FileOp::Modified
    );
    let diff = handle.history_diff(Some(2), Some(2000)).unwrap();
    assert!(diff.contains("-one"), "{diff}");
    assert!(diff.contains("+two"), "{diff}");
    let status = handle.history_status().unwrap();
    assert_eq!(status.turns, 2);
    assert!(status.bytes > 0);

    // History-backed RestoreFile tool: turn 1 created the file, so restore
    // deletes it and records file_restored.
    let turn3 = handle.prompt("restore turn 1").unwrap();
    assert!(!work.join("notes.txt").exists());
    let result = turn3
        .events
        .iter()
        .find(|event| event.kind == "tool_result" && event.payload["call_id"] == "c4")
        .expect("restore tool result");
    assert_eq!(result.payload["is_error"], false, "{:?}", result);
    assert!(
        result.payload["output"]
            .as_str()
            .unwrap()
            .contains("deleted"),
        "{:?}",
        result
    );
    assert!(
        handle
            .events()
            .unwrap()
            .iter()
            .any(|event| event.kind == "file_restored"),
        "durable file_restored event"
    );
    assert!(
        turn2.events.iter().any(|e| e.kind == "file_changed"),
        "turn2 recorded file_changed"
    );
    let first_body = requests.lock().unwrap()[0].clone();
    assert!(first_body.contains("RestoreFile"), "{first_body}");

    // Drift refusal without force: turn 2 expected "two" after the turn, but
    // the file is currently absent.
    let err = handle.restore_files(Some(2), None, false).unwrap_err();
    assert_eq!(err.category, omnicode_sdk::ErrorCategory::Runtime);
    assert!(err.message.contains("drifted"), "{}", err.message);
    handle.restore_files(Some(2), None, true).unwrap();
    assert_eq!(fs::read_to_string(work.join("notes.txt")).unwrap(), "one\n");
    // Modifying outside the turn then forcing restores the pre-turn content.
    fs::write(work.join("notes.txt"), "external\n").unwrap();
    let err = handle.restore_files(Some(2), None, false).unwrap_err();
    assert!(err.message.contains("drifted"), "{}", err.message);
    assert_eq!(
        fs::read_to_string(work.join("notes.txt")).unwrap(),
        "external\n"
    );
    handle.restore_files(Some(2), None, true).unwrap();
    assert_eq!(fs::read_to_string(work.join("notes.txt")).unwrap(), "one\n");

    // Optional history export includes records and snapshot blobs.
    let without = handle.export_with_history(false).unwrap();
    assert!(without.get("history").is_none());
    let with = handle.export_with_history(true).unwrap();
    assert_eq!(with["history"]["records"].as_array().unwrap().len(), 2);
    assert!(!with["history"]["blobs"].as_object().unwrap().is_empty());
    let harness_export = harness
        .export_session_with_history(&handle.id(), true)
        .unwrap();
    assert!(harness_export.get("history").is_some());
}

#[test]
fn file_restore_flag_gates_tool_and_method() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var(KEY_ENV, "sk-policy") };

    let (base, requests) = serve(vec![sse_text("plain answer")]);
    write_config(&home, &base, "yolo", "");
    let harness = harness(&home, &work);
    let handle = harness.create_session("flag off").unwrap();
    handle.prompt("hello").unwrap();
    let body = requests.lock().unwrap()[0].clone();
    assert!(!body.contains("RestoreFile"), "{body}");
    let err = handle.restore_files(None, None, false).unwrap_err();
    assert_eq!(err.category, omnicode_sdk::ErrorCategory::Config);
    assert!(err.message.contains("disabled"), "{}", err.message);
}
