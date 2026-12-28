//! Long-turn message-shape integration (spec 0043): steer + durable reminders,
//! strict role alternation on every captured request, request == reconstructed history.

use std::fs;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use omnicode_providers::Role;
use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::{Harness, runtime};
use serde_json::{Value, json};

fn write_config(home: &std::path::Path, base_url: &str) {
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
api_key_env = "OMNICODE_MSG_SHAPE_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    fs::create_dir_all(home).unwrap();
    fs::write(home.join("config.toml"), cfg).unwrap();
}

fn sse_text(text: &str) -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        json!({"choices":[{"delta":{"content": text}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":3}}),
    )
}

fn serve(responses: Vec<(u64, String)>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = Arc::new(Mutex::new(responses));
    let requests = Arc::new(Mutex::new(Vec::new()));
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
                let (delay, body) = {
                    let mut q = queue.lock().unwrap();
                    if q.is_empty() {
                        (0, String::new())
                    } else {
                        q.remove(0)
                    }
                };
                if delay > 0 {
                    std::thread::sleep(Duration::from_millis(delay));
                }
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

fn assert_chat_roles_alternate(body: &Value) {
    let messages = body["messages"].as_array().unwrap();
    for pair in messages.windows(2) {
        let a = pair[0]["role"].as_str().unwrap();
        let b = pair[1]["role"].as_str().unwrap();
        assert_ne!(a, b, "adjacent same role {a}: {body}");
    }
}

fn chat_pairs(body: &Value) -> Vec<(String, String)> {
    body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .skip(1) // system prompt is separate from conversation history
        .map(|m| {
            (
                m["role"].as_str().unwrap().to_string(),
                m["content"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

#[test]
fn long_turn_with_steer_reminders_alternates_and_matches_history() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_MSG_SHAPE_KEY", "sk-shape") };
    let (base, requests) = serve(vec![
        (350, sse_text("first answer")),
        (0, sse_text("final answer")),
    ]);
    write_config(&home, &format!("{base}/v1"));
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("shape").unwrap();
    // Seed durable todo state + a prior assistant turn so the stale-todo
    // reminder is due; create an active goal so its reminder is injected too.
    handle
        .append_event(
            "todo_updated",
            json!({"todos": [{"title": "Write code", "status": "in_progress"}]}),
        )
        .unwrap();
    handle
        .append_event("assistant_message", json!({"text": "previous work"}))
        .unwrap();
    let _goal = handle.create_goal("Ship it", None, false).unwrap();
    handle.set_plan_mode(true).unwrap();

    let worker_handle = handle.clone();
    let worker = std::thread::spawn(move || worker_handle.prompt("do the work"));
    let start = Instant::now();
    while !handle.has_active_turn() && start.elapsed().as_secs() < 5 {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(handle.has_active_turn(), "turn should be active");
    std::thread::sleep(Duration::from_millis(80));
    handle.steer("mid-turn steer").unwrap();
    let turn = worker.join().unwrap().unwrap();

    let captured = requests.lock().unwrap().clone();
    assert_eq!(captured.len(), 2, "steer must keep the turn running");
    let bodies: Vec<Value> = captured
        .iter()
        .map(|body| serde_json::from_str(body).unwrap())
        .collect();
    for body in &bodies {
        assert_chat_roles_alternate(body);
        assert_eq!(body["messages"][0]["role"], "system");
    }
    let first_texts: String = bodies[0]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "user")
        .filter_map(|m| m["content"].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(first_texts.contains("The current date is"), "{first_texts}");
    assert!(first_texts.contains("Start every task"), "{first_texts}");
    assert!(first_texts.contains("Ship it"), "{first_texts}");
    assert!(
        bodies[0]["messages"][0]["content"]
            .as_str()
            .unwrap()
            .contains("Plan mode is active")
    );
    assert!(bodies[1]["messages"].as_array().unwrap().iter().any(|m| {
        m["role"] == "user"
            && m["content"]
                .as_str()
                .unwrap_or("")
                .contains("mid-turn steer")
    }));
    // Durable reminder + steer-delivery events exist.
    for source in ["date", "todo", "goal"] {
        assert!(
            turn.events
                .iter()
                .any(|e| e.kind == "reminder_injected" && e.payload["source"] == source),
            "missing reminder {source}: {:?}",
            turn.events
        );
    }
    assert!(turn.events.iter().any(|e| e.kind == "steer_delivered"));

    // The last request equals history reconstructed from the events before the
    // final assistant response (persisted history == live request).
    let all_events = handle.events().unwrap();
    let final_assistant_seq = all_events
        .iter()
        .filter(|e| e.kind == "assistant_message")
        .map(|e| e.seq)
        .max()
        .unwrap();
    let prefix: Vec<SdkEvent> = all_events
        .into_iter()
        .filter(|e| e.seq < final_assistant_seq)
        .collect();
    let expected = runtime::history_from_events(&prefix);
    let expected_pairs: Vec<(String, String)> = expected
        .iter()
        .map(|m| {
            let role = match m.role {
                Role::User => "user",
                Role::Assistant => "assistant",
                Role::Tool => "tool",
                Role::System => "system",
            };
            (role.to_string(), m.text())
        })
        .collect();
    assert_eq!(chat_pairs(&bodies[1]), expected_pairs);
    // No synthetic user row injected mid-loop: only prompt(+reminders) and steer.
    let user_rows = bodies[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "user")
        .count();
    assert_eq!(user_rows, 2);
}
