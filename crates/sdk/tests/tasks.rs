//! SDK runtime wiring for background tasks (spec 0020a): Bash background task
//! records/logs/events and the task tools advertised to the model.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

fn config(home: &std::path::Path, base_url: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"
context_window = 200000

[permissions]
mode = "yolo"

[providers.local]
base_url = "{base_url}"
auth = "bearer"
api_key_env = "OMNICODE_SDK_TASKS_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

fn serve(responses: Vec<String>) -> (String, Arc<Mutex<Vec<serde_json::Value>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = Arc::new(Mutex::new(responses));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let queue = queue.clone();
            let captured = captured.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut end = None;
                let mut total = 0usize;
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
                        total = e + cl;
                        if buf.len() >= total {
                            break;
                        }
                    }
                }
                if let Some(e) = end
                    && buf.len() >= total
                    && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&buf[e..total])
                {
                    captured.lock().unwrap().push(value);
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

fn tool_names(request: &serde_json::Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|t| {
                    t.get("function")
                        .and_then(|f| f.get("name"))
                        .or_else(|| t.get("name"))
                        .and_then(|n| n.as_str())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn bash_background_task_records_logs_and_events_through_sdk() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_TASKS_KEY", "sk-tasks") };
    let (url, requests) = serve(vec![
        tool_call_step(
            "b1",
            "Bash",
            serde_json::json!({
                "command": "printf wired",
                "run_in_background": true,
                "description": "wired background task"
            }),
        ),
        text_step("done"),
    ]);
    config(&home, &url);
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("tasks").unwrap();
    let turn = handle.prompt("start a background task").unwrap();
    let result = turn
        .events
        .iter()
        .find(|e| e.kind == "tool_result" && e.payload["call_id"] == "b1")
        .expect("Bash tool result");
    assert_eq!(result.payload["is_error"], false, "{}", result.payload);
    let output = result.payload["output"].as_str().unwrap();
    assert!(output.contains("task_id: task-1"), "{output}");

    let reqs = requests.lock().unwrap();
    let names = tool_names(&reqs[0]);
    for required in ["Bash", "TaskList", "TaskOutput", "TaskStop", "WaitFor"] {
        assert!(
            names.contains(&required.to_string()),
            "{required} not in {names:?}"
        );
    }
    drop(reqs);

    // Durably recorded task + log + events.
    let tasks_dir = home.join("sessions").join(handle.id()).join("tasks");
    let mut record = serde_json::Value::Null;
    for _ in 0..300 {
        if let Ok(text) = std::fs::read_to_string(tasks_dir.join("task-1.json"))
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
            && value["status"]
                .as_str()
                .is_some_and(|s| s != "running" && s != "pending")
        {
            record = value;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(record["id"], "task-1");
    assert_eq!(record["session"], handle.id());
    assert_eq!(record["kind"], "process");
    let task_log = record["output_path"]
        .as_str()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    assert_eq!(record["status"], "completed", "{record} log={task_log}");
    assert_eq!(record["exit_code"], 0, "{record}");
    assert!(
        record["command"].as_str().unwrap().contains("printf wired"),
        "{}",
        record["command"]
    );
    assert_eq!(record["detached"], true);
    assert!(
        record["output_path"]
            .as_str()
            .unwrap()
            .ends_with("task-1.log")
    );

    let mut events = handle.events().unwrap();
    for _ in 0..200 {
        if events.iter().any(|e| e.kind == "task_completed") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
        events = handle.events().unwrap();
    }
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    assert!(kinds.contains(&"task_created"), "{kinds:?}");
    assert!(kinds.contains(&"task_completed"), "{kinds:?}");
    let completed = events.iter().find(|e| e.kind == "task_completed").unwrap();
    assert_eq!(completed.payload["task_id"], "task-1");
    assert_eq!(completed.payload["status"], "completed");
    let log = std::fs::read_to_string(tasks_dir.join("task-1.log")).unwrap();
    assert_eq!(log, "wired");
}
