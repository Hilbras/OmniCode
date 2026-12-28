//! SDK plan-mode flow with the EnterPlanMode tool (spec 0021e): the tool call
//! enables plan mode for the next turn and blocks workspace writes.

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
api_key_env = "OMNICODE_SDK_ENTERPLAN_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

fn serve(responses: Vec<String>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = std::sync::Arc::new(std::sync::Mutex::new(responses));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let queue = queue.clone();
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
    format!("http://{addr}")
}

fn sse(chunks: &[serde_json::Value]) -> String {
    let mut body = String::new();
    for c in chunks {
        body.push_str(&format!("data: {c}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    body
}

fn text_step(text: &str) -> String {
    sse(&[
        serde_json::json!({"choices":[{"delta":{"content":text}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

fn tool_call_step(id: &str, name: &str, args: serde_json::Value) -> String {
    sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments":args.to_string()}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

#[test]
fn enter_plan_mode_tool_enables_plan_mode_and_blocks_next_turn_writes() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let bad = work.join("other.txt");
    unsafe { std::env::set_var("OMNICODE_SDK_ENTERPLAN_KEY", "sk-plan") };
    config(&home, "http://127.0.0.1:1");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let base = serve(vec![
        tool_call_step("e1", "EnterPlanMode", serde_json::json!({})),
        text_step("plan mode ready"),
        tool_call_step(
            "w1",
            "Write",
            serde_json::json!({"path": bad, "content": "should be blocked"}),
        ),
        text_step("write refused"),
    ]);
    config(&home, &base);
    let handle = harness.create_session("enter plan live").unwrap();
    let turn = handle.prompt("enter plan mode").unwrap();
    assert!(handle.plan_mode(), "EnterPlanMode toggles plan mode");
    assert!(
        turn.events.iter().any(|e| e.kind == "note"
            && e.payload["plan_mode"] == true
            && e.payload["plan_entered"] == true),
        "{:?}",
        turn.events
    );
    assert!(handle.plan_file_path().parent().unwrap().is_dir());

    let turn = handle.prompt("now write").unwrap();
    assert!(!bad.exists(), "plan mode must block workspace writes");
    let denied = turn
        .events
        .iter()
        .find(|e| e.kind == "tool_result" && e.payload["call_id"] == "w1")
        .expect("write tool_result");
    assert_eq!(denied.payload["is_error"], true);
    assert!(
        denied.payload["output"]
            .as_str()
            .unwrap()
            .contains("Plan mode is active"),
        "{}",
        denied.payload
    );
}
