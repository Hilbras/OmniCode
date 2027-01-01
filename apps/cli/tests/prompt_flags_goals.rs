//! Prompt-mode session/model/skills/add-dir flags and headless goals
//! (spec 0027b) against a mock SSE provider.

mod common;

use common::{MockProvider, run_cli, stderr, stdout, text_step, tool_call_step, write_config};
use serde_json::{Value, json};

fn setup(responses: Vec<String>) -> (tempfile::TempDir, std::path::PathBuf, MockProvider) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let provider = MockProvider::start(responses);
    write_config(&home, &provider.url);
    (dir, home, provider)
}

fn resume_session_id(output: &str) -> String {
    output
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .find_map(|value| {
            if value.get("type").and_then(Value::as_str) == Some("session.resume_hint") {
                value
                    .get("session_id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
            } else {
                None
            }
        })
        .expect("session.resume_hint line")
}

fn write_skill(dir: &std::path::Path, name: &str, description: &str) {
    let root = dir.join(name);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\nBody for {name}.\n"),
    )
    .unwrap();
}

#[test]
fn model_override_session_resume_and_continue() {
    let (_dir, home, provider) = setup(vec![
        text_step("FIRST"),
        text_step("SECOND"),
        text_step("THIRD"),
        text_step("FOURTH"),
    ]);
    let work = home.parent().unwrap().join("work");
    let work_model = home.parent().unwrap().join("work-model");
    std::fs::create_dir_all(&work_model).unwrap();

    let overridden = run_cli(
        &home,
        &work_model,
        &["-p", "one", "-m", "local/other-model"],
        None,
    );
    assert!(overridden.status.success(), "{}", stderr(&overridden));
    assert_eq!(provider.requests()[0]["model"], "other-model");

    let first = run_cli(
        &home,
        &work,
        &["-p", "one", "--output-format", "stream-json"],
        None,
    );
    assert!(first.status.success(), "{}", stderr(&first));
    let session_id = resume_session_id(&stdout(&first));
    assert!(session_id.starts_with("s-"), "{session_id}");

    let resumed = run_cli(
        &home,
        &work,
        &[
            "-p",
            "two",
            "--session",
            &session_id,
            "--output-format",
            "stream-json",
        ],
        None,
    );
    assert!(resumed.status.success(), "{}", stderr(&resumed));
    assert_eq!(resume_session_id(&stdout(&resumed)), session_id);

    let continued = run_cli(
        &home,
        &work,
        &[
            "-p",
            "three",
            "--continue",
            "--output-format",
            "stream-json",
        ],
        None,
    );
    assert!(continued.status.success(), "{}", stderr(&continued));
    assert_eq!(resume_session_id(&stdout(&continued)), session_id);

    let missing = run_cli(&home, &work, &["-p", "hi", "--session", "s-missing"], None);
    assert_eq!(missing.status.code(), Some(1));
    assert!(
        stderr(&missing).contains("Session \"s-missing\" not found."),
        "{}",
        stderr(&missing)
    );
}

#[test]
fn skills_dir_replaces_user_and_project_roots() {
    let (_dir, home, provider) = setup(vec![text_step("S1"), text_step("S2")]);
    let work = home.parent().unwrap().join("work");
    write_skill(&home.join("skills"), "user-skill", "Built-in user skill");
    let custom = home.parent().unwrap().join("custom-skills");
    write_skill(&custom, "custom-skill", "Custom directory skill");

    let with_flag = run_cli(
        &home,
        &work,
        &[
            "-p",
            "list skills",
            "--skills-dir",
            custom.to_str().unwrap(),
        ],
        None,
    );
    assert!(with_flag.status.success(), "{}", stderr(&with_flag));
    let first = provider.requests();
    assert_eq!(first.len(), 1);
    let text = first[0].to_string();
    assert!(
        text.contains("custom-skill"),
        "explicit skill missing: {text}"
    );
    assert!(
        !text.contains("user-skill"),
        "--skills-dir must replace the user roots: {text}"
    );

    let without_flag = run_cli(&home, &work, &["-p", "list skills"], None);
    assert!(without_flag.status.success(), "{}", stderr(&without_flag));
    let second = provider.requests()[1].to_string();
    assert!(
        second.contains("user-skill"),
        "default user skill missing: {second}"
    );
    assert!(!second.contains("custom-skill"), "{second}");
}

#[test]
fn add_dir_requires_directories_and_reaches_the_run() {
    let (_dir, home, provider) = setup(vec![text_step("ADD DIR OK")]);
    let work = home.parent().unwrap().join("work");
    let extra = home.parent().unwrap().join("extra");
    std::fs::create_dir_all(&extra).unwrap();

    let missing = home.parent().unwrap().join("missing-dir");
    let invalid = run_cli(
        &home,
        &work,
        &["-p", "hi", "--add-dir", missing.to_str().unwrap()],
        None,
    );
    assert_eq!(invalid.status.code(), Some(1));
    assert!(
        stderr(&invalid).contains("--add-dir") && stderr(&invalid).contains("is not a directory"),
        "{}",
        stderr(&invalid)
    );
    assert!(provider.requests().is_empty());

    let allowed = run_cli(
        &home,
        &work,
        &["-p", "with extra dir", "--add-dir", extra.to_str().unwrap()],
        None,
    );
    assert!(allowed.status.success(), "{}", stderr(&allowed));
    assert!(
        stdout(&allowed).contains("ADD DIR OK"),
        "{}",
        stdout(&allowed)
    );
    assert!(provider.request_text().contains("with extra dir"));
}

#[test]
fn goal_mode_maps_terminal_statuses_to_exit_codes_and_summary() {
    // Complete -> exit 0, text summary on stderr, only the objective is sent.
    let (_dir, home, provider) = setup(vec![tool_call_step(
        "g1",
        "UpdateGoal",
        json!({"status": "complete"}),
    )]);
    let work = home.parent().unwrap().join("work");
    let complete = run_cli(&home, &work, &["-p", "/goal Ship it"], None);
    assert_eq!(complete.status.code(), Some(0), "{}", stderr(&complete));
    let err = stderr(&complete);
    assert!(err.contains("Goal [complete]"), "{err}");
    assert!(err.contains("(turns:"), "{err}");
    assert!(provider.request_text().contains("Ship it"));
    assert!(!provider.request_text().contains("/goal Ship it"));

    // Blocked -> exit 3.
    let (dir2, home2, _provider2) = setup(vec![tool_call_step(
        "g2",
        "UpdateGoal",
        json!({"status": "blocked"}),
    )]);
    let work2 = home2.parent().unwrap().join("work");
    let blocked = run_cli(&home2, &work2, &["-p", "/goal Ship it"], None);
    assert_eq!(blocked.status.code(), Some(3), "{}", stderr(&blocked));
    assert!(
        stderr(&blocked).contains("Goal [blocked]"),
        "{}",
        stderr(&blocked)
    );
    drop(dir2);

    // Continuation: an active goal runs another turn with the continuation prompt.
    let (_dir3, home3, provider3) = setup(vec![
        text_step("WORKING"),
        tool_call_step("g3", "UpdateGoal", json!({"status": "complete"})),
    ]);
    let work3 = home3.parent().unwrap().join("work");
    let continued = run_cli(&home3, &work3, &["-p", "/goal Ship more"], None);
    assert_eq!(continued.status.code(), Some(0), "{}", stderr(&continued));
    assert_eq!(provider3.requests().len(), 2);
    assert!(
        provider3
            .request_text()
            .contains("Continue working toward the active goal"),
        "{}",
        provider3.request_text()
    );
    assert!(
        stderr(&continued).contains("Goal [complete]"),
        "{}",
        stderr(&continued)
    );

    // stream-json goal summary line.
    let (_dir4, home4, _provider4) = setup(vec![tool_call_step(
        "g4",
        "UpdateGoal",
        json!({"status": "complete"}),
    )]);
    let work4 = home4.parent().unwrap().join("work");
    let json_run = run_cli(
        &home4,
        &work4,
        &["-p", "/goal JSON goal", "--output-format", "stream-json"],
        None,
    );
    assert_eq!(json_run.status.code(), Some(0));
    let lines: Vec<Value> = stdout(&json_run)
        .lines()
        .map(|line| serde_json::from_str(line).expect("ndjson"))
        .collect();
    let summary = lines
        .iter()
        .find(|line| line.get("type").and_then(Value::as_str) == Some("goal.summary"))
        .expect("goal.summary line");
    assert!(summary["goalId"].is_string(), "{summary}");
    assert_eq!(summary["status"], "complete");
    assert!(summary.get("reason").is_some(), "{summary}");
    assert!(summary["turnsUsed"].is_number(), "{summary}");
    assert!(summary["tokensUsed"].is_number(), "{summary}");
    assert!(summary["wallClockMs"].is_number(), "{summary}");
    let hint_index = lines
        .iter()
        .position(|line| line.get("type").and_then(Value::as_str) == Some("session.resume_hint"))
        .expect("resume hint");
    let summary_index = lines
        .iter()
        .position(|line| line.get("type").and_then(Value::as_str) == Some("goal.summary"))
        .expect("summary");
    assert!(
        summary_index < hint_index,
        "summary precedes the resume hint"
    );

    // Malformed create command fails before any model request.
    let (_dir5, home5, provider5) = setup(vec![]);
    let work5 = home5.parent().unwrap().join("work");
    let malformed = run_cli(&home5, &work5, &["-p", "/goal replace"], None);
    assert_eq!(malformed.status.code(), Some(1));
    assert!(
        stderr(&malformed).contains("Provide a goal objective"),
        "{}",
        stderr(&malformed)
    );
    assert!(provider5.requests().is_empty());
}
