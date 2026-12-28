//! SDK retry integration: incomplete SSE stream is preserved, continued, and
//! retried; `retry_scheduled` lands on the durable wire log.

use std::fs;
use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;
use serde_json::Value;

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
api_key_env = "OMNICODE_RETRY_SDK_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    fs::write(home.join("config.toml"), cfg).unwrap();
}

fn serve(bodies: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = Arc::new(Mutex::new(bodies));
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

#[test]
fn incomplete_sse_stream_is_preserved_continued_and_retried() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_RETRY_SDK_KEY", "sk-retry") };
    let partial = format!(
        "data: {}\n\n",
        serde_json::json!({"choices":[{"delta":{"content":"partial answer"}}]})
    );
    let complete = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":"continued answer"}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    );
    let (base, requests) = serve(vec![partial, complete]);
    write_config(&home, &format!("{base}/v1"));
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("retry").unwrap();
    let turn = handle.prompt("hello").unwrap();

    assert_eq!(requests.lock().unwrap().len(), 2);
    let second: Value = serde_json::from_str(&requests.lock().unwrap()[1]).unwrap();
    let messages = format!("{}", second["messages"]);
    assert!(messages.contains("partial answer"), "{messages}");
    assert!(messages.contains("interrupted mid-stream"), "{messages}");

    let assistants: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "assistant_message")
        .collect();
    assert_eq!(assistants.len(), 2, "{:?}", turn.events);
    assert_eq!(assistants[0].payload["text"], "partial answer");
    assert_eq!(assistants[0].payload["partial"], true);
    assert_eq!(assistants[1].payload["text"], "continued answer");
    assert_ne!(assistants[0].payload["id"], assistants[1].payload["id"]);
    assert!(turn.events.iter().any(|e| {
        e.kind == "retry_scheduled" && e.payload["error_class"] == "incomplete_stream"
    }));
    // Persisted on the wire log as well.
    let durable = handle.events().unwrap();
    assert!(durable.iter().any(|e| e.kind == "retry_scheduled"));
}
