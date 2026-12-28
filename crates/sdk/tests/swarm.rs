//! End-to-end swarm mode + `AgentSwarm` tool wiring through the SDK runtime
//! (spec 0038b): durable enter/exit events, reminders, auto-exit, approval
//! auto-approve and single-tool-call veto.

use std::io::{Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use omnicode_sdk::approvals::{ApprovalDecision, ApprovalRequest, ApprovalResponse};
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::session_swarm::{SWARM_MODE_ENTER, SWARM_MODE_EXIT};
use omnicode_sdk::{Harness, SessionHandle};

fn config(home: &std::path::Path, base_url: &str, mode: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"
context_window = 200000

[permissions]
mode = "{mode}"

[providers.local]
base_url = "{base_url}"
auth = "bearer"
api_key_env = "OMNICODE_SDK_SWARM_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

struct Server {
    url: String,
    requests: Arc<Mutex<Vec<serde_json::Value>>>,
}

fn serve(responses: Vec<String>) -> Server {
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
    Server {
        url: format!("http://{addr}"),
        requests,
    }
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

fn tool_calls_step(calls: &[(&str, &str, serde_json::Value)]) -> String {
    let tool_calls: Vec<serde_json::Value> = calls
        .iter()
        .enumerate()
        .map(|(idx, (id, name, args))| {
            serde_json::json!({
                "index": idx,
                "id": id,
                "function": {"name": name, "arguments": args.to_string()}
            })
        })
        .collect();
    sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls": tool_calls}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

fn tool_call_step(id: &str, name: &str, args: serde_json::Value) -> String {
    tool_calls_step(&[(id, name, args)])
}

fn swarm_args(description: &str) -> serde_json::Value {
    serde_json::json!({
        "description": description,
        "prompt_template": "Review {{item}}",
        "items": ["src/a.ts", "src/b.ts"]
    })
}

fn harness(home: &std::path::Path, work: &std::path::Path, url: &str, mode: &str) -> SessionHandle {
    unsafe { std::env::set_var("OMNICODE_SDK_SWARM_KEY", "sk-swarm") };
    config(home, url, mode);
    let harness = Harness::with_options(HarnessOptions::new(home).with_cwd(work)).unwrap();
    harness.create_session("swarm").unwrap()
}

fn swarm_reminder_events(handle: &SessionHandle) -> Vec<(String, String)> {
    handle
        .events()
        .unwrap()
        .into_iter()
        .filter(|e| {
            e.kind == "reminder_injected"
                && e.payload.get("source").and_then(|v| v.as_str()) == Some("swarm_mode")
        })
        .map(|e| {
            (
                e.payload["swarm_state"].as_str().unwrap_or("").to_string(),
                e.payload["text"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

#[test]
fn manual_mode_injects_enter_once_and_exit_when_non_trailing() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let server = serve(vec![
        text_step("first answer"),
        text_step("second answer"),
        text_step("third answer"),
    ]);
    let handle = harness(&home, &work, &server.url, "yolo");
    handle.set_swarm_mode(true, "manual").unwrap();
    assert_eq!(handle.swarm_mode_trigger().as_deref(), Some("manual"));

    handle.prompt("first prompt").unwrap();
    let reminders = swarm_reminder_events(&handle);
    assert_eq!(reminders.len(), 1, "{reminders:?}");
    assert_eq!(reminders[0].0, "active");
    assert!(reminders[0].1.contains("Swarm Mode"), "{}", reminders[0].1);

    // Still active: no duplicate enter reminder, but history keeps it.
    handle.prompt("second prompt").unwrap();
    assert_eq!(swarm_reminder_events(&handle).len(), 1);
    {
        let requests = server.requests.lock().unwrap();
        assert!(requests[1]["messages"].to_string().contains("Swarm Mode"));
    }

    // Exit after messages makes the enter reminder non-trailing -> exit reminder.
    handle.set_swarm_mode(false, "manual").unwrap();
    handle.prompt("third prompt").unwrap();
    let reminders = swarm_reminder_events(&handle);
    assert_eq!(reminders.len(), 2, "{reminders:?}");
    assert_eq!(reminders[1].0, "inactive");
    assert!(reminders[1].1.contains("Swarm Mode has ended."));
}

#[test]
fn task_trigger_auto_exits_on_turn_end() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let server = serve(vec![text_step("task done")]);
    let handle = harness(&home, &work, &server.url, "yolo");
    handle.set_swarm_mode(true, "task").unwrap();
    let turn = handle.prompt("one-shot task").unwrap();
    let turn_kinds: Vec<&str> = turn.events.iter().map(|e| e.kind.as_str()).collect();
    let all = handle.events().unwrap();
    let kinds: Vec<&str> = all.iter().map(|e| e.kind.as_str()).collect();
    assert!(kinds.contains(&SWARM_MODE_ENTER), "{kinds:?}");
    assert!(turn_kinds.contains(&SWARM_MODE_EXIT), "{turn_kinds:?}");
    assert!(handle.swarm_mode_trigger().is_none());
    let reminders = swarm_reminder_events(&handle);
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].0, "active");
}

#[test]
fn agent_swarm_tool_runs_children_and_auto_exits_tool_trigger() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let server = serve(vec![
        tool_call_step("sw1", "AgentSwarm", swarm_args("Review changed files")),
        text_step("child result one"),
        text_step("child result two"),
        text_step("parent final"),
    ]);
    let handle = harness(&home, &work, &server.url, "yolo");
    let child_events = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let captured = child_events.clone();
    let live_kinds = Arc::new(Mutex::new(Vec::<String>::new()));
    let live_captured = live_kinds.clone();
    handle.on_event(move |event| {
        if event.seq == 0 && event.kind == "child_event" {
            let agent = event.payload["agent_id"].as_str().unwrap_or("").to_string();
            let kind = event.payload["kind"].as_str().unwrap_or("").to_string();
            captured.lock().unwrap().push((agent, kind));
        } else if event.seq > 0 {
            live_captured.lock().unwrap().push(event.kind.clone());
        }
    });
    let turn = handle.prompt("run a swarm").unwrap();
    let kinds: Vec<&str> = turn.events.iter().map(|e| e.kind.as_str()).collect();
    let all = handle.events().unwrap();
    let all_kinds: Vec<&str> = all.iter().map(|e| e.kind.as_str()).collect();
    assert!(kinds.contains(&"swarm_started"), "{kinds:?}");
    assert!(kinds.contains(&"swarm_item"), "{kinds:?}");
    assert!(kinds.contains(&"swarm_completed"), "{kinds:?}");
    assert!(all_kinds.contains(&"agent_spawned"), "{all_kinds:?}");
    assert!(all_kinds.contains(&"agent_completed"), "{all_kinds:?}");
    let enters: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == SWARM_MODE_ENTER)
        .collect();
    assert_eq!(enters.len(), 1, "{kinds:?}");
    assert_eq!(enters[0].payload["trigger"], "tool");
    assert!(kinds.contains(&SWARM_MODE_EXIT), "{kinds:?}");
    assert!(handle.swarm_mode_trigger().is_none());
    // Tool-triggered swarms never inject enter/exit reminders.
    assert!(swarm_reminder_events(&handle).is_empty());
    let result = turn
        .events
        .iter()
        .find(|e| e.kind == "tool_result" && e.payload["name"] == "AgentSwarm")
        .expect("AgentSwarm tool_result");
    assert_eq!(result.payload["is_error"], false, "{}", result.payload);
    let output = result.payload["output"].as_str().unwrap();
    assert!(
        output.contains("<summary>completed: 2</summary>"),
        "{output}"
    );
    assert!(output.contains("<agent_swarm_result>"), "{output}");
    let requests = server.requests.lock().unwrap();
    let first_tools = requests[0]["tools"].to_string();
    assert!(first_tools.contains("AgentSwarm"), "{first_tools}");
    let child_events = child_events.lock().unwrap();
    assert!(
        child_events
            .iter()
            .any(|(agent, kind)| agent.starts_with("agent-") && kind == "assistant_delta"),
        "{child_events:?}"
    );
    // Parent lifecycle events must reach live subscribers (TUI panel/cards),
    // not just the durable wire log.
    let live = live_kinds.lock().unwrap();
    assert!(live.iter().any(|kind| kind == "agent_spawned"), "{live:?}");
    assert!(
        live.iter().any(|kind| kind == "agent_completed"),
        "{live:?}"
    );
    assert!(live.iter().any(|kind| kind == "swarm_started"), "{live:?}");
    assert!(live.iter().any(|kind| kind == "swarm_item"), "{live:?}");
}

#[test]
fn manual_mode_auto_approves_agent_swarm_tool() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let server = serve(vec![
        tool_call_step("sw1", "AgentSwarm", swarm_args("Review changed files")),
        text_step("child result one"),
        text_step("child result two"),
        text_step("parent final"),
    ]);
    let handle = harness(&home, &work, &server.url, "manual");
    let approvals = Arc::new(AtomicUsize::new(0));
    let count = approvals.clone();
    handle.set_approval_handler(Arc::new(move |_req: ApprovalRequest| {
        count.fetch_add(1, Ordering::SeqCst);
        ApprovalResponse {
            decision: ApprovalDecision::Deny,
            reason: None,
        }
    }));
    handle.set_swarm_mode(true, "manual").unwrap();
    let turn = handle.prompt("run a swarm").unwrap();
    let kinds: Vec<&str> = turn.events.iter().map(|e| e.kind.as_str()).collect();
    let all = handle.events().unwrap();
    let all_kinds: Vec<&str> = all.iter().map(|e| e.kind.as_str()).collect();
    assert!(all_kinds.contains(&"agent_spawned"), "{all_kinds:?}");
    assert!(kinds.contains(&"swarm_completed"), "{kinds:?}");
    assert_eq!(
        approvals.load(Ordering::SeqCst),
        0,
        "AgentSwarm auto-approved"
    );
    // Manual swarm mode persists across the turn.
    assert_eq!(handle.swarm_mode_trigger().as_deref(), Some("manual"));
}

#[test]
fn mixed_agent_swarm_batch_is_vetoed_before_execution() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let server = serve(vec![
        tool_calls_step(&[
            ("sw1", "AgentSwarm", swarm_args("Review changed files")),
            ("b1", "Bash", serde_json::json!({"command": "echo hi"})),
        ]),
        text_step("retry later"),
    ]);
    let handle = harness(&home, &work, &server.url, "yolo");
    let turn = handle.prompt("mixed batch").unwrap();
    let errors: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "tool_result" && e.payload["is_error"] == true)
        .collect();
    assert_eq!(errors.len(), 2, "{:?}", turn.events);
    for error in &errors {
        assert!(
            error.payload["output"]
                .as_str()
                .unwrap()
                .contains("must be the only tool call"),
            "{}",
            error.payload
        );
    }
    assert!(!turn.events.iter().any(|e| e.kind == "agent_spawned"));
}
