//! SDK full compaction flow: handoff shape in history, lifecycle events,
//! recovery footer (todos/state/journal pointer), overflow retry, and
//! auto-compaction before a turn.

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

fn config(home: &std::path::Path, base_url: &str, window: u64) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"
context_window = {window}

[permissions]
mode = "yolo"

[providers.local]
base_url = "{base_url}"
auth = "bearer"
api_key_env = "OMNICODE_SDK_COMPACT_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

/// Mock provider that records request bodies and serves scripted responses.
fn serve(responses: Vec<String>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = std::sync::Arc::new(std::sync::Mutex::new(responses));
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let reqs = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let queue = queue.clone();
            let reqs = reqs.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut end = None;
                while let Ok(n) = stream.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if end.is_none() {
                        end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
                    }
                    if let Some(e) = end {
                        let head = String::from_utf8_lossy(&buf[..e]).to_ascii_lowercase();
                        let cl = head
                            .lines()
                            .find_map(|l| {
                                l.strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buf.len() >= e + cl {
                            reqs.lock()
                                .unwrap()
                                .push(String::from_utf8_lossy(&buf[e..]).to_string());
                            break;
                        }
                    }
                }
                let body = {
                    let mut q = queue.lock().unwrap();
                    if q.is_empty() {
                        String::new()
                    } else {
                        q.remove(0)
                    }
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    (format!("http://{addr}"), requests)
}

fn sse_text(text: &str) -> String {
    let body = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":text}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":1500,"completion_tokens":500}})
    );
    body
}

fn tool_call_step(id: &str, name: &str, args: serde_json::Value) -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments":args.to_string()}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    )
}

#[test]
fn manual_compaction_records_handoff_events_and_rebuilds_history() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_COMPACT_KEY", "sk-compact") };
    let summary = "## Objective\n- Ship it\n\n## Work State\n### Active\n- tests";
    let (base, requests) = serve(vec![
        // Turn 1: TodoList write + answer.
        tool_call_step(
            "c1",
            "TodoList",
            serde_json::json!({"todos":[{"title":"Write code","status":"in_progress"}]}),
        ),
        sse_text("Tracked."),
        // Turn 2: plain answer.
        sse_text("Second answer."),
        // Compaction summary call.
        sse_text(summary),
    ]);
    config(&home, &format!("{base}/v1"), 200_000);
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("compact flow").unwrap();
    handle.prompt("first prompt").unwrap();
    handle.prompt("second prompt").unwrap();
    let events_before = handle.events().unwrap();
    assert!(
        events_before.iter().any(|e| e.kind == "tool_result"),
        "todo write recorded"
    );
    // Manual compaction.
    let applied = handle
        .compact_with_instruction(Some("keep the API notes"))
        .unwrap();
    assert_eq!(applied.kind, "compaction_applied");
    assert!(
        applied.payload["summary"]
            .as_str()
            .unwrap()
            .starts_with(summary),
        "{}",
        applied.payload["summary"]
    );
    assert_eq!(applied.payload["instruction"], "keep the API notes");
    assert_eq!(applied.payload["compacted_count"], 6);
    assert!(applied.payload["tokens_before"].as_u64().unwrap() > 0);
    assert!(applied.payload["tokens_after"].as_u64().unwrap() > 0);
    // The todo list is appended as `## TODO List`.
    assert!(
        applied.payload["summary"]
            .as_str()
            .unwrap()
            .contains("## TODO List")
    );
    // Context summary carries the recovery footer pieces.
    let context_summary = applied.payload["context_summary"].as_str().unwrap();
    assert!(
        context_summary.contains("## State at Compaction"),
        "{context_summary}"
    );
    assert!(
        !context_summary.contains("- Goal"),
        "no goal set: {context_summary}"
    );
    assert!(
        context_summary.contains("- Todos: 0 pending, 1 in progress, 0 done"),
        "{context_summary}"
    );
    assert!(
        context_summary.contains("## Context Recovery"),
        "{context_summary}"
    );
    assert!(context_summary.contains("wire.jsonl"), "{context_summary}");
    // Lifecycle events recorded.
    let events = handle.events().unwrap();
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    assert!(kinds.contains(&"compaction_started"), "{kinds:?}");
    assert!(kinds.contains(&"compaction_applied"), "{kinds:?}");
    assert!(kinds.contains(&"compaction_completed"), "{kinds:?}");
    // History rebuilt to the handoff shape.
    let history = omnicode_sdk::runtime::history_from_events(&events);
    // 2 real user prompts + summary + continuation (no recent context: small).
    assert!(history.len() >= 3, "{history:?}");
    let summary_msg = history
        .iter()
        .find(|m| m.text().contains("## Objective"))
        .expect("summary message in history");
    assert!(
        summary_msg
            .text()
            .contains("The conversation so far has been compacted")
    );
    assert_eq!(
        summary_msg.origin,
        omnicode_providers::MessageOrigin::CompactionSummary
    );
    let continuation = history
        .iter()
        .find(|m| m.text().contains("Context compaction is complete"))
        .expect("continuation message");
    assert_eq!(
        continuation.origin,
        omnicode_providers::MessageOrigin::Injection
    );
    // Real user prompts preserved verbatim.
    let user_texts: Vec<String> = history
        .iter()
        .filter(|m| m.origin == omnicode_providers::MessageOrigin::User)
        .map(|m| m.text())
        .collect();
    assert!(
        user_texts.contains(&"first prompt".to_string()),
        "{user_texts:?}"
    );
    assert!(
        user_texts.contains(&"second prompt".to_string()),
        "{user_texts:?}"
    );
    // The compaction request carried the instruction and no tools.
    let reqs = requests.lock().unwrap();
    let compact_req = reqs.last().unwrap();
    assert!(compact_req.contains("Optional user instruction"));
    assert!(compact_req.contains("keep the API notes"));
    assert!(!compact_req.contains("\"tools\""));
}

#[test]
fn compaction_request_overflow_retries_with_shrunk_history() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_COMPACT_KEY", "sk-compact") };
    let big = "x".repeat(20_000);
    // Turn 1: user + assistant big text. Then compaction: first attempt fails
    // with an HTTP 400 context-overflow error, second succeeds.
    let (base, requests) = serve(vec![
        sse_text(&big),
        // Failure response: HTTP 400 (serve() always sends 200, so the mock
        // returns an error body that fails to decode → treated as failure).
        String::new(),
        sse_text("## Objective\n- ok"),
    ]);
    config(&home, &format!("{base}/v1"), 200_000);
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("overflow").unwrap();
    handle.prompt("first prompt").unwrap();
    let applied = handle.compact().unwrap();
    assert_eq!(applied.kind, "compaction_applied");

    assert!(
        applied.payload["summary"]
            .as_str()
            .unwrap()
            .contains("## Objective")
    );
    // The retry ran with a smaller request than the first attempt.
    let reqs = requests.lock().unwrap();
    assert!(
        reqs.len() >= 3,
        "expected prompt + 2 compaction attempts: {}",
        reqs.len()
    );
    let first_compact_len = reqs[1].len();
    let retry_len = reqs[2].len();
    assert!(
        retry_len < first_compact_len,
        "retry should be smaller: {retry_len} vs {first_compact_len}"
    );
}

#[test]
fn auto_compaction_runs_before_a_turn_when_window_is_near() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_COMPACT_KEY", "sk-compact") };
    let big = "x".repeat(8_000); // 2000 tokens
    let (base, _requests) = serve(vec![
        // Turn 1 answer (big).
        sse_text(&big),
        // Auto-compaction summary before turn 2.
        sse_text("## Objective\n- compacted"),
        // Turn 2 answer.
        sse_text("after compaction"),
    ]);
    // Window 2000 tokens: after turn 1 the history (~2010 tokens) is over the
    // 0.85 trigger.
    config(&home, &format!("{base}/v1"), 2_000);
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("auto compact").unwrap();
    handle.prompt("first prompt").unwrap();
    let before = handle.events().unwrap();
    assert!(
        !before.iter().any(|e| e.kind == "compaction_applied"),
        "no compaction after turn 1 yet"
    );
    let turn2 = handle.prompt("second prompt").unwrap();
    let events = handle.events().unwrap();
    assert!(
        events.iter().any(|e| e.kind == "compaction_applied"),
        "auto compaction should run before turn 2: {:?}",
        events.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>()
    );
    assert!(
        turn2.events.iter().any(|e| e.kind == "compaction_applied"),
        "auto compaction events folded into the turn"
    );
    // History after auto-compaction has the summary message.
    let history = omnicode_sdk::runtime::history_from_events(&events);
    assert!(
        history.iter().any(|m| m
            .text()
            .contains("The conversation so far has been compacted")),
        "summary message present"
    );
}

#[test]
fn auto_compaction_can_be_disabled_in_config() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_COMPACT_KEY", "sk-compact") };
    let big = "x".repeat(8_000);
    let (base, _requests) = serve(vec![sse_text(&big), sse_text("second answer")]);
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"
context_window = 2000

[permissions]
mode = "yolo"

[compaction]
auto = false

[providers.local]
base_url = "{base}/v1"
auth = "bearer"
api_key_env = "OMNICODE_SDK_COMPACT_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("auto off").unwrap();
    handle.prompt("first prompt").unwrap();
    handle.prompt("second prompt").unwrap();
    let events = handle.events().unwrap();
    assert!(!events.iter().any(|e| e.kind == "compaction_applied"));
}
