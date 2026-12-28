//! SDK runtime tests: full prompt loop against local mock providers.

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

// --- M1 runtime: full prompt loop against a local mock OpenAI server ---

fn sdk_config_with_local_provider(home: &std::path::Path, base_url: &str) {
    sdk_config_with_key_env(home, base_url, "OMNICODE_TEST_LOCAL_KEY");
}

/// Write a local-provider config whose key comes from `key_env` (tests use
/// distinct env names so parallel tests cannot race on one variable).
fn sdk_config_with_key_env(home: &std::path::Path, base_url: &str, key_env: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "yolo"

[providers.local]
base_url = "{}"
auth = "bearer"
api_key_env = "{key_env}"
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

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runtime_prompt_runs_model_tool_loop_and_records_events() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::write(work.join("hello.txt"), "hi from file").unwrap();
    let read_args =
        serde_json::json!({"path": work.join("hello.txt").to_string_lossy()}).to_string();
    let step1 = format!(
        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_r1","function":{"name":"Read","arguments": read_args}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":7,"completion_tokens":3}}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}]}),
    );
    let step2 = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":"The file says: hi from file"}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":11,"completion_tokens":6}}),
    );
    let base = mock_provider(vec![step1, step2]).await;
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    sdk_config_with_local_provider(&home, &base);
    // Env var key for the local provider.
    unsafe { std::env::set_var("OMNICODE_TEST_LOCAL_KEY", "sk-local") };

    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("runtime test").unwrap();
    let turn = handle.prompt("what is in hello.txt?").unwrap();
    assert!(turn.events.iter().any(|e| e.kind == "prompt_submitted"));
    assert!(turn.events.iter().any(|e| e.kind == "tool_call"));
    let tool_results: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(tool_results.len(), 1, "{:?}", turn.events);
    assert!(
        tool_results[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("hi from file")
    );
    let messages: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "assistant_message")
        .collect();
    assert_eq!(messages.len(), 2, "{:?}", turn.events);
    assert_eq!(messages[1].payload["text"], "The file says: hi from file");
    // Wire log has the recorded events.
    let events = handle.events().unwrap();
    assert!(events.iter().any(|e| e.kind == "assistant_message"));
    assert!(events.iter().any(|e| e.kind == "tool_result"));
    // History survives for a follow-up turn.
    let history = omnicode_sdk::runtime::history_from_events(&events);
    assert!(
        history
            .iter()
            .any(|m| m.role == omnicode_providers::Role::Tool)
    );
    assert!(
        history
            .iter()
            .any(|m| m.role == omnicode_providers::Role::Assistant)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runtime_prompt_reports_missing_api_key_as_config_error() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    sdk_config_with_key_env(&home, "http://127.0.0.1:1", "OMNICODE_TEST_MISSING_KEY");
    unsafe { std::env::remove_var("OMNICODE_TEST_MISSING_KEY") };
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(dir.path())).unwrap();
    let handle = harness.create_session("no key").unwrap();
    // Credentials store is empty too → typed config error.
    let err = handle.prompt("hi").unwrap_err();
    assert_eq!(err.category, omnicode_sdk::ErrorCategory::Config);
    assert!(err.message.contains("missing API key"), "{}", err.message);
    // The prompt was recorded and a note explains the failure.
    let events = handle.events().unwrap();
    assert!(events.iter().any(|e| e.kind == "prompt_submitted"));
    assert!(
        events
            .iter()
            .any(|e| e.kind == "note" && e.payload["phase"] == "config")
    );
}

#[test]
fn history_from_events_replays_undo_and_compaction() {
    let mk = |seq: u64, kind: &str, payload: serde_json::Value| omnicode_sdk::events::SdkEvent {
        seq,
        kind: kind.to_string(),
        payload,
        ts: 0,
        agent_id: "main".into(),
        session_id: "s-test".into(),
        hash: String::new(),
    };
    let events = vec![
        mk(1, "prompt_submitted", serde_json::json!({"text": "one"})),
        mk(
            2,
            "assistant_message",
            serde_json::json!({"text": "reply one"}),
        ),
        mk(3, "prompt_submitted", serde_json::json!({"text": "two"})),
        mk(
            4,
            "assistant_message",
            serde_json::json!({
                "text": "calling",
                "tool_calls": [{"id": "c1", "name": "Read", "args": {"path": "a"}}]
            }),
        ),
        mk(
            5,
            "tool_result",
            serde_json::json!({"call_id": "c1", "name": "Read", "output": "data", "is_error": false}),
        ),
        mk(6, "session_undone", serde_json::json!({"turn": 2})),
    ];
    let history = omnicode_sdk::runtime::history_from_events(&events);
    assert_eq!(history.len(), 2);
    assert_eq!(history[0].text(), "one");
    assert_eq!(history[1].text(), "reply one");
    let compacted = vec![
        mk(1, "prompt_submitted", serde_json::json!({"text": "one"})),
        mk(
            2,
            "compaction_applied",
            serde_json::json!({"summary": "earlier stuff"}),
        ),
    ];
    let history = omnicode_sdk::runtime::history_from_events(&compacted);
    assert_eq!(history.len(), 1);
    assert!(history[0].text().contains("earlier stuff"));
}
