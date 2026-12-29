//! CLI `session compact` shares the manual `/compact` parser with the TUI (0045b).

use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_omnicode"))
        .args(args)
        .output()
        .expect("binary runs")
}

#[test]
fn session_compact_preview_and_apply_without_model() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let store = omnicode_sdk::SessionStore::open(&home).unwrap();
    let meta = store.create("CLI compact").unwrap();
    for (kind, payload) in [
        ("prompt_submitted", serde_json::json!({"text": "first"})),
        (
            "assistant_message",
            serde_json::json!({"text": "reply one"}),
        ),
        ("prompt_submitted", serde_json::json!({"text": "second"})),
        (
            "assistant_message",
            serde_json::json!({"text": "reply two"}),
        ),
    ] {
        store
            .append_event(&meta.id, omnicode_sdk::MAIN_AGENT, kind, payload)
            .unwrap();
    }
    let home_arg = home.display().to_string();
    let before = store
        .records(&meta.id, omnicode_sdk::MAIN_AGENT)
        .unwrap()
        .len();

    let preview = run(&[
        "--home",
        &home_arg,
        "session",
        "compact",
        &meta.id,
        "--preview",
        "here",
        "1",
        "focus",
        "tests",
    ]);
    assert!(preview.status.success(), "{preview:?}");
    let stdout = String::from_utf8_lossy(&preview.stdout);
    assert!(stdout.contains("Preview — no changes made."), "{stdout}");
    assert!(
        stdout.contains("Boundary: keeping the last 1 exchange(s)"),
        "{stdout}"
    );
    assert!(stdout.contains("Focus topic: \"focus tests\""), "{stdout}");
    assert_eq!(
        store
            .records(&meta.id, omnicode_sdk::MAIN_AGENT)
            .unwrap()
            .len(),
        before
    );

    let applied = run(&[
        "--home",
        &home_arg,
        "session",
        "compact",
        &meta.id,
        "here",
        "1",
        "--aggressive",
    ]);
    assert!(applied.status.success(), "{applied:?}");
    let events = store.records(&meta.id, omnicode_sdk::MAIN_AGENT).unwrap();
    let note = events
        .iter()
        .rev()
        .find(|e| e.kind == "note" && e.payload["compact_requested"] == true)
        .expect("compact_requested note");
    assert_eq!(note.payload["partial"], true);
    assert_eq!(note.payload["keep_last"], 1);
    assert_eq!(note.payload["aggressive"], true);
}
