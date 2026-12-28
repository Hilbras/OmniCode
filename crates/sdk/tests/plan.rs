//! SDK plan-mode flow: plan file path, prompt reminders, write guard,
//! ExitPlanMode and the plan-mode note recorded on exit.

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
api_key_env = "OMNICODE_SDK_PLAN_KEY"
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

fn tool_call_step(id: &str, name: &str, args: serde_json::Value) -> String {
    sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments":args.to_string()}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

#[test]
fn plan_mode_flow_writes_plan_file_and_exits_plan_mode() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let other = work.join("other.txt");
    unsafe { std::env::set_var("OMNICODE_SDK_PLAN_KEY", "sk-plan") };
    config(&home, "http://127.0.0.1:1");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("plan flow").unwrap();
    let plan_file = handle.plan_file_path();
    let base = serve(vec![
        tool_call_step(
            "c1",
            "Write",
            serde_json::json!({"path": other, "content": "should be blocked"}),
        ),
        tool_call_step(
            "c2",
            "Write",
            serde_json::json!({"path": plan_file, "content": "# Plan\n\n1. Ship it"}),
        ),
        tool_call_step("c3", "ExitPlanMode", serde_json::json!({})),
    ]);
    config(&home, &format!("{base}/v1"));
    handle.set_plan_mode(true).unwrap();
    assert!(handle.plan_mode());
    let turn = handle.prompt("make a plan").unwrap();
    assert!(
        !other.exists(),
        "other file must not be written in plan mode"
    );
    assert_eq!(
        std::fs::read_to_string(&plan_file).unwrap(),
        "# Plan\n\n1. Ship it"
    );
    let tool_results: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(tool_results.len(), 3, "{:?}", turn.events);
    assert_eq!(tool_results[0].payload["is_error"], true);
    assert_eq!(tool_results[1].payload["is_error"], false);
    assert_eq!(tool_results[2].payload["is_error"], false);
    assert!(
        tool_results[2].payload["output"]
            .as_str()
            .unwrap()
            .contains("Plan mode deactivated"),
        "{}",
        tool_results[2].payload["output"]
    );
    // ExitPlanMode deactivated plan mode and recorded the note.
    assert!(!handle.plan_mode());
    assert!(
        handle
            .events()
            .unwrap()
            .iter()
            .any(|e| e.kind == "note" && e.payload["plan_mode"] == false),
        "{:?}",
        handle.events().unwrap()
    );
}

#[test]
fn plan_reminder_is_included_in_the_system_prompt() {
    let cwd = std::path::Path::new("/tmp/work");
    let plan = std::path::Path::new("/tmp/plans/plan.md");
    let base = omnicode_sdk::plan::system_prompt(cwd, false, None);
    assert!(!base.contains("Plan mode is active"));
    let reminder = omnicode_sdk::plan::system_prompt(cwd, true, Some(plan));
    assert!(reminder.contains("Plan mode is active"));
    assert!(reminder.contains("Plan file: /tmp/plans/plan.md"));
    assert!(reminder.contains("ExitPlanMode"));
}
