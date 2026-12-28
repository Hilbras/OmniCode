//! SDK todo flow: TodoList write records a durable `todo_updated` event and a
//! subsequent prompt injects the old stale-todo reminder into the model history.

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

fn config(home: &std::path::Path, base_url: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "yolo"

[providers.local]
base_url = "{base_url}"
auth = "bearer"
api_key_env = "OMNICODE_SDK_TODO_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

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

fn sse(chunks: &[serde_json::Value]) -> String {
    let mut body = String::new();
    for c in chunks {
        body.push_str(&format!("data: {c}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    body
}

fn tool_call_step(id: &str, name: &str, args: serde_json::Value) -> String {
    sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments":args.to_string()}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

fn text_step(text: &str) -> String {
    sse(&[
        serde_json::json!({"choices":[{"delta":{"content":text},"finish_reason":"stop"}],"usage":{"prompt_tokens":6,"completion_tokens":3}}),
    ])
}

#[test]
fn todo_write_records_event_and_next_prompt_gets_stale_reminder() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_TODO_KEY", "sk-todo") };
    // Turn 1: model calls TodoList (write), then finishes with text.
    // Turn 2: plain text — the SDK must have injected the stale todo reminder.
    let (base, requests) = serve(vec![
        tool_call_step(
            "c1",
            "TodoList",
            serde_json::json!({"todos": [
                {"title": "Write code", "status": "in_progress"},
                {"title": "Add tests", "status": "pending"}
            ]}),
        ),
        text_step("Tracked."),
        text_step("Continuing."),
    ]);
    config(&home, &format!("{base}/v1"));
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("todo flow").unwrap();
    let turn1 = handle.prompt("track my work").unwrap();
    let updates: Vec<_> = turn1
        .events
        .iter()
        .filter(|e| e.kind == "todo_updated")
        .collect();
    assert_eq!(updates.len(), 1, "{:?}", turn1.events);
    assert_eq!(updates[0].payload["todos"][0]["title"], "Write code");
    // Tool result carries the old copy.
    let result = turn1
        .events
        .iter()
        .find(|e| e.kind == "tool_result")
        .unwrap();
    assert!(
        result.payload["output"]
            .as_str()
            .unwrap()
            .contains("Todo list updated.")
    );
    // Durable state survives in the wire log.
    let events = handle.events().unwrap();
    assert_eq!(omnicode_sdk::todo::items_from_events(&events).len(), 2);
    // Turn 2: one assistant turn has passed since the write → reminder is due
    // and recorded as a durable note.
    let turn2 = handle.prompt("what next").unwrap();
    assert!(
        turn2.events.iter().any(|e| e.kind == "note"
            && e.payload.get("todo_reminder").and_then(|v| v.as_bool()) == Some(true)),
        "{:?}",
        turn2.events
    );
    // The reminder reached the model in the second prompt's request.
    let reqs = requests.lock().unwrap();
    let last = reqs.last().expect("second request captured");
    assert!(
        last.contains("Start every task by creating a todo list with the TodoList tool"),
        "reminder missing from model request: {last}"
    );
    assert!(last.contains("Current todo list:"));
    assert!(last.contains("1. [in_progress] Write code"));
    assert!(last.contains("2. [pending] Add tests"));
    assert!(last.contains("<system-reminder>"));
    assert!(!reqs[0].contains("Start every task by creating a todo list"));
}

#[test]
fn todo_query_only_turn_does_not_emit_todo_updated() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_TODO_KEY", "sk-todo") };
    let (base, _requests) = serve(vec![
        tool_call_step("c1", "TodoList", serde_json::json!({})),
        text_step("Empty list."),
    ]);
    config(&home, &format!("{base}/v1"));
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("todo query").unwrap();
    let turn = handle.prompt("what's my list").unwrap();
    assert!(!turn.events.iter().any(|e| e.kind == "todo_updated"));
    let result = turn
        .events
        .iter()
        .find(|e| e.kind == "tool_result")
        .unwrap();
    assert_eq!(result.payload["output"], "Todo list is empty.");
}
