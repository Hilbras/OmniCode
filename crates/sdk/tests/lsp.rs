//! SDK LSP wiring tests (spec 0021g): default per-session pool through the
//! `Lsp` tool and an end-to-end agent turn calling `Lsp` over the fake server.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::tools::{Tool, ToolContext, builtins};
use serde_json::{Value, json};

fn fake_server_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../lsp/tests/fake_lsp.py")
}

fn toml_string_path(path: &Path) -> String {
    let text = path
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{text}\"")
}

fn setup_workspace(dir: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let work = dir.join("work");
    let home = dir.join("home");
    std::fs::create_dir_all(work.join("src")).unwrap();
    std::fs::create_dir_all(work.join(".omnicode")).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(work.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    let file = work.join("src/lib.rs");
    std::fs::write(&file, "// ERROR\n// TODO\n").unwrap();
    let log = work.join("lsp.log");
    let toml = format!(
        "request_timeout_ms = 3000\ndiagnostics_timeout_ms = 1000\n\n[servers.rust]\ncommand = \"python3\"\nargs = [{}]\nenv = {{ FAKE_LSP_LOG = {} }}\n",
        toml_string_path(&fake_server_path()),
        toml_string_path(&log)
    );
    std::fs::write(work.join(".omnicode/lsp.toml"), toml).unwrap();
    (work, home, log)
}

fn read_log(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn wait_for_log(path: &Path, event: &str, timeout: Duration) -> Vec<Value> {
    let deadline = Instant::now() + timeout;
    loop {
        let entries = read_log(path);
        if entries.iter().any(|entry| entry["event"] == event) {
            return entries;
        }
        if Instant::now() >= deadline {
            return entries;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn session_lsp_port_runs_default_pool_through_tool() {
    let dir = tempfile::tempdir().unwrap();
    let (work, home, log) = setup_workspace(dir.path());
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("lsp").unwrap();
    let port = handle.lsp_port();
    let registry = builtins::registry();
    let tool: Arc<dyn Tool> = registry
        .resolve("Lsp")
        .expect("Lsp registered")
        .tool
        .clone();
    let ctx = ToolContext::new(&work).with_lsp_port(port.clone());

    let diagnostics = omnicode_sdk::runtime::block_on(async {
        tool.execute(
            json!({"operation": "diagnostics", "path": "src/lib.rs"}),
            &ctx,
        )
        .await
    });
    assert!(!diagnostics.is_error, "{}", diagnostics.content);
    assert_eq!(
        diagnostics.content,
        "Diagnostics for src/lib.rs (2):\n  1:1 error: fake error [fake E1]\n  2:1 warning: fake todo [fake W1]"
    );
    let metadata = diagnostics.metadata.unwrap();
    assert_eq!(metadata["operation"], "diagnostics");
    assert_eq!(metadata["server"], "rust");
    assert_eq!(metadata["language"], "rust");
    assert_eq!(metadata["count"], 2);
    assert_eq!(metadata["truncated"], false);

    let hover = omnicode_sdk::runtime::block_on(async {
        tool.execute(
            json!({"operation": "hover", "path": "src/lib.rs", "line": 1, "character": 3}),
            &ctx,
        )
        .await
    });
    assert!(!hover.is_error, "{}", hover.content);
    assert_eq!(
        hover.content,
        "Hover at src/lib.rs:1:3 (rust):\nhover rust v1 at 0:2"
    );
    let entries = wait_for_log(&log, "initialized", Duration::from_secs(2));
    assert!(entries.iter().any(|entry| entry["event"] == "initialize"));
    assert!(entries.iter().any(|entry| entry["event"] == "didOpen"));
    assert!(entries.iter().any(|entry| entry["event"] == "hover"));

    omnicode_sdk::runtime::block_on(port.shutdown());
    let entries = wait_for_log(&log, "exit", Duration::from_secs(2));
    assert!(entries.iter().any(|entry| entry["event"] == "shutdown"));
    assert!(entries.iter().any(|entry| entry["event"] == "exit"));
}

struct Server {
    url: String,
    requests: Arc<Mutex<Vec<Value>>>,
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
                    && let Ok(value) = serde_json::from_slice::<Value>(&buf[e..total])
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

fn sse(chunks: &[Value]) -> String {
    let mut body = String::new();
    for chunk in chunks {
        body.push_str(&format!("data: {chunk}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    body
}

fn tool_call_step(id: &str, name: &str, args: Value) -> String {
    sse(&[
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments":args.to_string()}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

fn text_step(text: &str) -> String {
    sse(&[
        json!({"choices":[{"delta":{"content":text}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

fn write_model_config(home: &Path, url: &str) {
    let cfg = format!(
        r#"
[permissions]
mode = "yolo"

[model]
provider = "local"
model = "local/test-model"

[providers.local]
base_url = "{url}/v1"
auth = "none"
wire = "openai-chat"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

#[test]
fn sdk_agent_turn_calls_lsp_tool_end_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let (work, home, log) = setup_workspace(dir.path());
    let server = serve(vec![
        tool_call_step(
            "l1",
            "Lsp",
            json!({"operation": "diagnostics", "path": "src/lib.rs"}),
        ),
        text_step("done"),
    ]);
    write_model_config(&home, &server.url);
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("lsp turn").unwrap();
    let turn = handle.prompt("check diagnostics").unwrap();
    let result = turn
        .events
        .iter()
        .find(|event| event.kind == "tool_result" && event.payload["call_id"] == "l1")
        .expect("Lsp tool result event");
    assert_eq!(result.payload["is_error"], false, "{}", result.payload);
    let output = result.payload["output"].as_str().unwrap();
    assert!(
        output.contains("Diagnostics for src/lib.rs (2):"),
        "{output}"
    );
    assert!(
        output.contains("1:1 error: fake error [fake E1]"),
        "{output}"
    );
    assert!(
        output.contains("2:1 warning: fake todo [fake W1]"),
        "{output}"
    );
    assert_eq!(result.payload["metadata"]["operation"], "diagnostics");
    assert_eq!(result.payload["metadata"]["server"], "rust");
    let requests = server.requests.lock().unwrap();
    let names: Vec<String> = requests[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str().map(str::to_string))
        .collect();
    assert!(names.contains(&"Lsp".to_string()), "{names:?}");
    let entries = wait_for_log(&log, "initialized", Duration::from_secs(2));
    assert!(entries.iter().any(|entry| entry["event"] == "didOpen"));
    assert!(
        entries
            .iter()
            .any(|entry| entry["event"] == "didOpen" && entry["language_id"] == "rust")
    );
}
