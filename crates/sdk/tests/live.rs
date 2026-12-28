//! SDK runtime live behavior: streaming deltas, interactive approvals, cancel.

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

fn sdk_config(home: &std::path::Path, base_url: &str, mode: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "{mode}"

[providers.local]
base_url = "{}"
auth = "bearer"
api_key_env = "OMNICODE_SDK_LIVE_KEY"
models = ["test-model"]
allow_private_network = true
"#,
        base_url
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

async fn mock_provider(responses: Vec<String>) -> String {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = std::sync::Arc::new(std::sync::Mutex::new(responses));
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let queue = queue.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut end = None;
                while let Ok(n) = sock.read(&mut chunk).await {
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
                let _ = sock.write_all(response.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

// --- live streaming, interactive approvals, cancellation ---

use std::sync::atomic::{AtomicBool, Ordering};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn subscriber_receives_live_token_deltas_before_turn_returns() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let step = format!(
        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":"Hel"}}]}),
        serde_json::json!({"choices":[{"delta":{"content":"lo"},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":2}}),
        serde_json::json!({"choices":[{"delta":{}}]}),
    );
    let base = mock_provider(vec![step]).await;
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    sdk_config(&home, &base, "yolo");
    unsafe { std::env::set_var("OMNICODE_SDK_LIVE_KEY", "sk-local") };

    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("streaming").unwrap();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::<(String, u64, String)>::new()));
    let sink = seen.clone();
    handle.on_event(move |ev| {
        let text = ev
            .payload
            .get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        sink.lock().unwrap().push((ev.kind, ev.seq, text));
    });
    let turn = handle.prompt("hi").unwrap();
    let events = seen.lock().unwrap().clone();
    // Ephemeral deltas arrive live with seq == 0 and are NOT in the durable turn.
    let deltas: Vec<&(String, u64, String)> = events
        .iter()
        .filter(|(k, seq, _)| k == "assistant_delta" && *seq == 0)
        .collect();
    assert!(!deltas.is_empty(), "{events:?}");
    let streamed: String = deltas.iter().map(|(_, _, t)| t.as_str()).collect();
    assert_eq!(streamed, "Hello");
    assert!(
        !turn.events.iter().any(|e| e.kind == "assistant_delta"),
        "deltas must not be written to the durable log: {:?}",
        turn.events.iter().map(|e| &e.kind).collect::<Vec<_>>()
    );
    // Durable events were also delivered live (same seq as in the returned turn).
    assert!(
        events
            .iter()
            .any(|(k, seq, _)| k == "assistant_message" && *seq > 0)
    );
    assert!(events.iter().any(|(k, _, _)| k == "turn_step"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn approval_handler_can_allow_a_risky_call_via_session_approval() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    // Step 1: Bash tool call. Step 2: final text after the tool result.
    let step1 = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_b1","function":{"name":"Bash","arguments":"{\"command\":\"printf approved-ok\"}"}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}),
    );
    let step2 = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":"ran it"}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":6,"completion_tokens":2}}),
    );
    let base = mock_provider(vec![step1, step2]).await;
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    // Ask When Needed (auto): routine tools auto-run, Bash asks.
    sdk_config(&home, &base, "yolo");
    let cfg = std::fs::read_to_string(home.join("config.toml")).unwrap();
    std::fs::write(
        home.join("config.toml"),
        cfg.replace("mode = \"yolo\"", "mode = \"auto\""),
    )
    .unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_LIVE_KEY", "sk-local") };

    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("approval").unwrap();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let asked_sink = asked.clone();
    handle.set_approval_handler(std::sync::Arc::new(move |req| {
        asked_sink.lock().unwrap().push(req.tool_name.clone());
        omnicode_sdk::ApprovalResponse::allow_session()
    }));
    let turn = handle.prompt("run printf").unwrap();
    assert_eq!(asked.lock().unwrap().as_slice(), &["Bash".to_string()]);
    let results: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(results.len(), 1, "{:?}", turn.events);
    assert!(
        results[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("approved-ok"),
        "{:?}",
        results[0]
    );
    let decided = turn
        .events
        .iter()
        .find(|e| e.kind == "approval_decided")
        .unwrap();
    assert_eq!(decided.payload["decision"], "allow_session");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn cancel_signals_a_running_turn() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    // Step 1: Bash command that sleeps (approved by yolo so it starts). Step 2: final.
    let step1 = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_slow","function":{"name":"Bash","arguments":"{\"command\":\"sleep 10\"}"}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}),
    );
    let base = mock_provider(vec![step1]).await;
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    sdk_config(&home, &base, "yolo");
    unsafe { std::env::set_var("OMNICODE_SDK_LIVE_KEY", "sk-local") };

    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("cancel").unwrap();
    let cancelled = std::sync::Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    let canceller = handle.clone();
    // From a separate thread, cancel shortly after the turn starts.
    let worker = std::thread::spawn(move || {
        let started = std::time::Instant::now();
        while started.elapsed() < std::time::Duration::from_secs(5) {
            std::thread::sleep(std::time::Duration::from_millis(150));
            if canceller.last_seq().unwrap_or(0) >= 3 {
                canceller.cancel().unwrap();
                flag.store(true, Ordering::SeqCst);
                break;
            }
        }
    });
    let turn = handle.prompt("sleep").unwrap();
    worker.join().unwrap();
    assert!(
        cancelled.load(Ordering::SeqCst),
        "cancel was never signalled"
    );
    let outcome = turn
        .events
        .iter()
        .rev()
        .find(|e| e.kind == "note" && e.payload.get("turn_outcome").is_some())
        .map(|e| e.payload["turn_outcome"].as_str().unwrap_or("").to_string())
        .unwrap_or_default();
    assert_eq!(
        outcome,
        "cancelled",
        "{:?}",
        turn.events.iter().map(|e| &e.kind).collect::<Vec<_>>()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn set_permission_manual_overrides_config_yolo_for_next_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let step1 = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_p1","function":{"name":"Bash","arguments":"{\"command\":\"printf should-not-run\"}"}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":4,"completion_tokens":2}}),
    );
    let step2 = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":"done"}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":6,"completion_tokens":2}}),
    );
    let base = mock_provider(vec![step1, step2]).await;
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    // Config says yolo (never ask)...
    sdk_config(&home, &base, "yolo");
    unsafe { std::env::set_var("OMNICODE_SDK_LIVE_KEY", "sk-local") };

    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("perm").unwrap();
    // ...but the session asks for manual (Always Ask).
    handle.set_permission("manual").unwrap();
    assert_eq!(handle.permission_mode().as_deref(), Some("manual"));
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let asked_sink = asked.clone();
    handle.set_approval_handler(std::sync::Arc::new(move |req| {
        asked_sink.lock().unwrap().push(req.tool_name.clone());
        omnicode_sdk::ApprovalResponse::deny("test")
    }));
    let turn = handle.prompt("run printf").unwrap();
    assert_eq!(
        asked.lock().unwrap().as_slice(),
        &["Bash".to_string()],
        "manual override must force an approval request: {:?}",
        turn.events
    );
    // Reopen the handle: the mode survives via the recorded note.
    let reopened = harness.get_session(&handle.id()).unwrap();
    assert_eq!(reopened.permission_mode().as_deref(), Some("manual"));
    // Invalid mode still rejected.
    assert!(handle.set_permission("bogus").is_err());
}
