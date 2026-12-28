//! SDK steer tests: `SessionHandle::steer` records `prompt_steered`, injects
//! into the running turn, rejects when no turn is active, and rebuilds
//! history in order.

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

fn sdk_config(home: &std::path::Path, base_url: &str) {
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
api_key_env = "OMNICODE_SDK_STEER_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

/// Mock provider: request 1 asks for a tool call, request 2 waits 400ms so
/// the test can steer mid-turn, request 3 answers after seeing the steer.
async fn mock_provider() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let reqs = requests.clone();
    tokio::spawn(async move {
        let mut n = 0usize;
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let reqs = reqs.clone();
            let idx = n;
            n += 1;
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut end = None;
                while let Ok(read) = sock.read(&mut chunk).await {
                    if read == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..read]);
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
                            let body = String::from_utf8_lossy(&buf[e..]).to_string();
                            reqs.lock().unwrap().push(body);
                            break;
                        }
                    }
                }
                let body = if idx == 0 {
                    format!(
                        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","function":{"name":"TodoRead","arguments":"{}"}}]}}]}),
                        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
                    )
                } else {
                    if idx == 1 {
                        tokio::time::sleep(std::time::Duration::from_millis(400)).await;
                    }
                    let text = if idx == 1 { "first answer" } else { "final" };
                    format!(
                        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                        serde_json::json!({"choices":[{"delta":{"content":text}}]}),
                        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":8,"completion_tokens":2}}),
                    )
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
                );
                let _ = sock.write_all(response.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    (format!("http://{addr}"), requests)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn steer_injects_into_running_turn_and_records_event() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let (base, requests) = mock_provider().await;
    sdk_config(&home, &base);
    unsafe { std::env::set_var("OMNICODE_SDK_STEER_KEY", "sk-local") };
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("steer").unwrap();
    let h = handle.clone();
    let worker = std::thread::spawn(move || h.prompt("initial prompt"));
    // Wait until the turn is running (active cancel token registered).
    let start = std::time::Instant::now();
    while !handle.has_active_turn() && start.elapsed().as_secs() < 5 {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(handle.has_active_turn(), "turn should be active");
    // Let the first tool step finish so the steer lands during request 2.
    std::thread::sleep(std::time::Duration::from_millis(80));
    let ev = handle.steer("steered text").unwrap();
    assert_eq!(ev.kind, "prompt_steered");
    assert_eq!(ev.payload["text"], "steered text");
    let turn = worker.join().unwrap().unwrap();
    // The model saw the steered message as a user message in a later request.
    let reqs = requests.lock().unwrap();
    assert!(
        reqs.iter().skip(1).any(|r| r.contains("steered text")),
        "steer never reached the model: {} requests",
        reqs.len()
    );
    drop(reqs);
    assert!(turn.events.iter().any(|e| e.kind == "prompt_steered"));
    // The steer was admitted through the durable inbox and consumed when the
    // agent loop delivered it at the step boundary.
    let all = handle.events().unwrap();
    assert!(all.iter().any(|e| e.kind == "inbox_enqueued"));
    assert!(all.iter().any(|e| e.kind == "inbox_delivered"));
    let delivered = all
        .iter()
        .find(|e| e.kind == "steer_delivered")
        .expect("steer_delivered recorded");
    assert!(
        delivered.payload["inbox_item_ids"]
            .as_array()
            .is_some_and(|ids| ids.len() == 1),
        "{:?}",
        delivered.payload
    );
    assert!(handle.inbox_pending().unwrap().is_empty());
    // History rebuild places the steered message as a user message.
    let history = omnicode_sdk::runtime::history_from_events(&turn.events);
    let user_texts: Vec<String> = history
        .iter()
        .filter(|m| m.role == omnicode_providers::Role::User)
        .flat_map(|m| {
            m.blocks.iter().filter_map(|b| match b {
                omnicode_providers::Block::Text { text } => Some(text.clone()),
                _ => None,
            })
        })
        .collect();
    assert!(
        user_texts.contains(&"steered text".to_string()),
        "{user_texts:?}"
    );
}

#[test]
fn steer_without_active_turn_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("config.toml"),
        "[model]\nprovider = \"local\"\nmodel = \"local/test-model\"\n",
    )
    .unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home)).unwrap();
    let handle = harness.create_session("no-turn").unwrap();
    let err = handle.steer("hello").unwrap_err();
    assert_eq!(err.message, "no active prompt to steer into");
    assert_eq!(err.code, "prompt_not_found");
}
