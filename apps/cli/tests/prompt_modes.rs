//! Prompt-mode output formats, stdin input formats and json-schema validation
//! (spec 0027b), driven through the real binary against a mock SSE provider.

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

#[test]
fn text_mode_prints_assistant_to_stdout_and_transcript_to_stderr() {
    let (_dir, home, provider) = setup(vec![
        tool_call_step("call-1", "Bash", json!({"command": "printf tool-out"})),
        text_step("FINAL ANSWER"),
    ]);
    let work = home.parent().unwrap().join("work");
    let output = run_cli(&home, &work, &["-p", "run it"], None);
    let out = stdout(&output);
    let err = stderr(&output);
    assert!(output.status.success(), "stderr: {err}\nstdout: {out}");
    // Assistant text on stdout with the transcript bullet.
    assert!(out.contains("• FINAL ANSWER"), "{out}");
    assert!(
        !out.contains("tool-out"),
        "tool output must stay off stdout: {out}"
    );
    // Version, transcript and resume hint on stderr.
    assert!(err.contains("omnicode version"), "{err}");
    assert!(err.contains("• tool Bash"), "{err}");
    assert!(err.contains("tool-out"), "{err}");
    assert!(
        err.contains("To resume this session: omnicode -r s-"),
        "{err}"
    );
    // The mock config uses manual permissions; prompt mode still ran the tool
    // (Never-Ask for the run) with no interactive approval.
    let requests = provider.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0]["model"], "test-model");
    assert!(provider.request_text().contains("run it"));
}

#[test]
fn stream_json_emits_ndjson_snapshot_assistant_tool_assistant_and_meta() {
    let (_dir, home, _provider) = setup(vec![
        tool_call_step("call-1", "Bash", json!({"command": "printf tool-out"})),
        text_step("FINAL ANSWER"),
    ]);
    let work = home.parent().unwrap().join("work");
    let output = run_cli(
        &home,
        &work,
        &["-p", "run it", "--output-format", "stream-json"],
        None,
    );
    let out = stdout(&output);
    let err = stderr(&output);
    assert!(output.status.success(), "stderr: {err}\nstdout: {out}");
    assert!(
        !out.contains("•"),
        "stream-json must not emit transcript bullets: {out}"
    );
    assert!(
        !err.contains("•"),
        "stream-json keeps transcript lines off stderr: {err}"
    );

    let lines: Vec<Value> = out
        .lines()
        .map(|line| serde_json::from_str(line).expect("valid NDJSON line"))
        .collect();
    // Normalize the dynamic version/session id and tool payload for a snapshot
    // of the line shapes and their order.
    let normalized: Vec<Value> = lines
        .iter()
        .map(|line| {
            let mut value = line.clone();
            match value.get("type").and_then(Value::as_str) {
                Some("system.version") => value["version"] = json!("<version>"),
                Some("session.resume_hint") => {
                    value["session_id"] = json!("<session>");
                    value["command"] = json!("omnicode -r <session>");
                    value["content"] = json!("To resume this session: omnicode -r <session>");
                }
                _ => {}
            }
            if value.get("role") == Some(&json!("tool")) {
                let content = value["content"].as_str().unwrap_or("");
                assert!(content.contains("tool-out"), "tool line content: {content}");
                value["content"] = json!("<output>");
            }
            value
        })
        .collect();
    let expected = vec![
        json!({"role": "meta", "type": "system.version", "version": "<version>"}),
        json!({
            "role": "assistant",
            "tool_calls": [{
                "type": "function",
                "id": "call-1",
                "function": {"name": "Bash", "arguments": "{\"command\":\"printf tool-out\"}"}
            }]
        }),
        json!({"role": "tool", "tool_call_id": "call-1", "content": "<output>"}),
        json!({"role": "assistant", "content": "FINAL ANSWER"}),
        json!({
            "role": "meta",
            "type": "session.resume_hint",
            "session_id": "<session>",
            "command": "omnicode -r <session>",
            "content": "To resume this session: omnicode -r <session>"
        }),
    ];
    assert_eq!(normalized, expected);
    for line in &lines {
        if line.get("role").and_then(Value::as_str) == Some("assistant") {
            assert!(
                line.get("thinking").is_none(),
                "thinking is excluded from stream-json: {line}"
            );
        }
    }
}

#[test]
fn input_formats_read_stdin_as_text_or_stream_json() {
    let (_dir, home, provider) = setup(vec![text_step("OK1"), text_step("OK2"), text_step("OK3")]);
    let work = home.parent().unwrap().join("work");

    let input = "{\"type\":\"user\",\"text\":\"hello\"}\n{\"type\":\"system\",\"text\":\"skip me\"}\n{\"type\":\"user\",\"content\":[{\"type\":\"text\",\"text\":\"world\"}]}\n";
    let output = run_cli(
        &home,
        &work,
        &["--input-format", "stream-json"],
        Some(input),
    );
    assert!(output.status.success(), "{}", stderr(&output));
    let text = provider.request_text();
    assert!(text.contains("hello\\nworld"), "{text}");
    assert!(!text.contains("skip me"), "{text}");

    let output = run_cli(
        &home,
        &work,
        &["--input-format", "text"],
        Some("from stdin please"),
    );
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(provider.request_text().contains("from stdin please"));

    let bare = run_cli(
        &home,
        &work,
        &["--input-format", "stream-json"],
        Some("\n\"bare string\"\n\n"),
    );
    assert!(bare.status.success(), "{}", stderr(&bare));
    assert!(provider.request_text().contains("bare string"));

    let bad = run_cli(
        &home,
        &work,
        &["--input-format", "stream-json"],
        Some("not json\n"),
    );
    assert_eq!(bad.status.code(), Some(1));
    assert!(
        stderr(&bad).contains("Invalid JSON input line"),
        "{}",
        stderr(&bad)
    );

    let no_text = run_cli(
        &home,
        &work,
        &["--input-format", "stream-json"],
        Some("{\"type\":\"user\"}\n"),
    );
    assert_eq!(no_text.status.code(), Some(1));
    assert!(
        stderr(&no_text).contains("Every stream-json input line must carry text."),
        "{}",
        stderr(&no_text)
    );

    let empty = run_cli(&home, &work, &["--input-format", "stream-json"], Some(""));
    assert_eq!(empty.status.code(), Some(1));
    assert!(
        stderr(&empty).contains("No input received on stdin."),
        "{}",
        stderr(&empty)
    );

    let empty_text = run_cli(&home, &work, &["--input-format", "text"], Some("  \n"));
    assert_eq!(empty_text.status.code(), Some(1));
    assert!(
        stderr(&empty_text).contains("No input received on stdin."),
        "{}",
        stderr(&empty_text)
    );
}

#[test]
fn json_schema_validates_the_final_answer() {
    let (dir, home, provider) = setup(vec![
        text_step("{\"answer\":\"42\"}"),
        text_step("```json\n{\"answer\":\"42\"}\n```"),
        text_step("I think the answer is 42"),
        text_step("{\"answer\":5}"),
    ]);
    let work = home.parent().unwrap().join("work");
    let schema_path = dir.path().join("schema.json");
    std::fs::write(
        &schema_path,
        r#"{"type":"object","required":["answer"],"properties":{"answer":{"type":"string"}},"additionalProperties":false}"#,
    )
    .unwrap();
    let schema_arg = schema_path.to_str().unwrap();

    let ok = run_cli(
        &home,
        &work,
        &["-p", "answer please", "--json-schema", schema_arg],
        None,
    );
    assert!(ok.status.success(), "{}", stderr(&ok));
    assert!(stdout(&ok).contains("answer"), "{}", stdout(&ok));
    assert!(
        provider
            .request_text()
            .contains("Respond with a single JSON value that conforms to this JSON Schema")
    );

    let fenced = run_cli(
        &home,
        &work,
        &["-p", "answer please", "--json-schema", schema_arg],
        None,
    );
    assert!(fenced.status.success(), "{}", stderr(&fenced));

    let prose = run_cli(
        &home,
        &work,
        &["-p", "answer please", "--json-schema", schema_arg],
        None,
    );
    assert_eq!(prose.status.code(), Some(1));
    let text = stderr(&prose);
    assert!(text.contains("does not match --json-schema"), "{text}");
    assert!(
        text.contains("the final answer is not valid JSON"),
        "{text}"
    );
    assert!(
        !text.contains("To resume this session"),
        "failed schema validation should not print a resume hint: {text}"
    );

    let mismatch = run_cli(
        &home,
        &work,
        &["-p", "answer please", "--json-schema", schema_arg],
        None,
    );
    assert_eq!(mismatch.status.code(), Some(1));
    let text = stderr(&mismatch);
    assert!(text.contains("does not match --json-schema"), "{text}");
    assert!(text.contains("$.answer"), "{text}");
    assert!(text.contains("expected string"), "{text}");

    // Invalid schema document fails before any run.
    let not_object = dir.path().join("array-schema.json");
    std::fs::write(&not_object, "[]").unwrap();
    let invalid = run_cli(
        &home,
        &work,
        &["-p", "hi", "--json-schema", not_object.to_str().unwrap()],
        None,
    );
    assert_eq!(invalid.status.code(), Some(1));
    assert!(
        stderr(&invalid).contains("must be an object"),
        "{}",
        stderr(&invalid)
    );
}
