//! End-to-end `Agent` tool wiring through the SDK runtime (spec 0019b): parent
//! → Agent tool → isolated child turn (same local SSE provider) → handoff.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::runtime::history_from_events;
use omnicode_sdk::subagent_runtime::append_synthetic_result;
use omnicode_sdk::{Harness, MAIN_AGENT};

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
api_key_env = "OMNICODE_SDK_SUBAGENT_KEY"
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
                .filter_map(|tool| {
                    tool.get("function")
                        .and_then(|f| f.get("name"))
                        .or_else(|| tool.get("name"))
                        .and_then(|n| n.as_str())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn agent_tool_runs_isolated_child_and_records_events() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_SUBAGENT_KEY", "sk-subagent") };
    let server = serve(vec![
        tool_call_step(
            "a1",
            "Agent",
            serde_json::json!({
                "prompt": "child work prompt",
                "description": "child task delegate",
                "run_in_background": false
            }),
        ),
        text_step("child handoff"),
        text_step("parent final"),
    ]);
    config(&home, &server.url);
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("subagents").unwrap();
    let turn = handle.prompt("delegate this").unwrap();
    let result = turn
        .events
        .iter()
        .find(|e| e.kind == "tool_result" && e.payload["call_id"] == "a1")
        .expect("Agent tool result");
    assert_eq!(result.payload["is_error"], false, "{}", result.payload);
    assert_eq!(result.payload["output"], "child handoff");
    let metadata = result.payload.get("metadata").expect("metadata");
    assert_eq!(metadata["agent_id"], "agent-1");
    assert_eq!(metadata["subagent_type"], "coder");
    assert_eq!(metadata["status"], "completed");

    let requests = server.requests.lock().unwrap();
    assert_eq!(
        requests.len(),
        3,
        "parent step 1, child step, parent step 2"
    );
    assert!(tool_names(&requests[0]).contains(&"Agent".to_string()));
    assert!(!tool_names(&requests[1]).contains(&"Agent".to_string()));
    assert!(
        requests[1]["messages"]
            .to_string()
            .contains("child work prompt")
    );
    assert!(
        !requests[1]["messages"]
            .to_string()
            .contains("delegate this")
    );
    let non_system: Vec<_> = requests[1]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] != "system")
        .collect();
    assert_eq!(
        non_system.len(),
        1,
        "child sees only its own prompt: {}",
        requests[1]["messages"]
    );
    assert!(
        non_system[0]["content"]
            .as_str()
            .unwrap()
            .contains("child work prompt")
    );
    drop(requests);

    let parent_events = handle.events().unwrap();
    let kinds: Vec<&str> = parent_events.iter().map(|e| e.kind.as_str()).collect();
    assert!(kinds.contains(&"agent_spawned"), "{kinds:?}");
    assert!(kinds.contains(&"agent_completed"), "{kinds:?}");
    // Parent sees the call + handoff result only, never the child transcript.
    for event in &parent_events {
        match event.kind.as_str() {
            "prompt_submitted" => {
                assert_ne!(
                    event.payload["text"].as_str(),
                    Some("child work prompt"),
                    "child prompt must not enter the parent log"
                );
            }
            "assistant_message" => {
                assert_ne!(
                    event.payload["text"].as_str(),
                    Some("child handoff"),
                    "child assistant text must not enter the parent log"
                );
            }
            _ => {}
        }
    }
    let store = omnicode_session::SessionStore::open(&home).unwrap();
    let child_records = store.records(&handle.id(), "agent-1").unwrap();
    let child_kinds: Vec<&str> = child_records.iter().map(|r| r.kind.as_str()).collect();
    assert!(child_kinds.contains(&"prompt_submitted"), "{child_kinds:?}");
    assert!(
        child_kinds.contains(&"assistant_message"),
        "{child_kinds:?}"
    );
    assert!(child_records.iter().all(|r| r.agent_id == "agent-1"));
    // Parent main log stays main-only.
    assert!(parent_events.iter().all(|e| e.agent_id == MAIN_AGENT));
}

#[test]
fn background_synthetic_result_is_durable_user_message_without_metadata_pollution() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let harness = Harness::open(&home).unwrap();
    let handle = harness.create_session("bg").unwrap();
    handle
        .append_event(
            "prompt_submitted",
            serde_json::json!({"text": "original prompt"}),
        )
        .unwrap();
    let before = handle.meta();
    let event = append_synthetic_result(&handle, "[agent-4] finished job").unwrap();
    assert_eq!(event.kind, "prompt_submitted");
    assert_eq!(event.payload["synthetic"], true);
    let events = handle.events().unwrap();
    let history = history_from_events(&events);
    let text = serde_json::to_string(&history).unwrap();
    assert!(text.contains("[agent-4] finished job"), "{text}");
    let after = handle.meta();
    assert_eq!(after.last_prompt, before.last_prompt);
    assert_eq!(after.title, before.title);
}

#[test]
fn bound_main_agent_profile_filters_tools_and_restores_on_resume() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_SUBAGENT_KEY", "sk-subagent") };
    let server = serve(vec![text_step("reviewed")]);
    config(&home, &server.url);
    let profile_file = work.join("reviewer.md");
    std::fs::write(
        &profile_file,
        "---\nname: reviewer\ndescription: Reviews changes\ntools: [Read]\n---\nREVIEWER_BODY for ${cwd}\n",
    )
    .unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("bound agent").unwrap();
    handle
        .bind_agent_profile("reviewer", Some(&profile_file))
        .unwrap();
    let bound = handle.main_agent_profile().expect("profile bound");
    assert_eq!(bound.name, "reviewer");
    assert_eq!(bound.file.as_deref(), Some(profile_file.as_path()));
    let turn = handle.prompt("review this").unwrap();
    assert!(!turn.events.is_empty());
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let names = tool_names(&requests[0]);
    assert_eq!(
        names,
        vec!["Read".to_string()],
        "profile allowlist filters tools: {names:?}"
    );
    let body = requests[0].to_string();
    assert!(body.contains("REVIEWER_BODY for"), "{body}");
    assert!(body.contains(&work.display().to_string()), "{body}");
    drop(requests);
    // New handle on the same session restores the bound profile from the wire log.
    let reopened = harness.get_session(&handle.id()).unwrap();
    assert_eq!(reopened.main_agent_profile(), Some(bound));
}
