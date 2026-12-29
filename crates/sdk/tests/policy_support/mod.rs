//! Shared mock provider + config helpers for policy gate tests (spec 0051b).
#![allow(dead_code)]

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use omnicode_sdk::{Harness, HarnessOptions};

pub fn serve(responses: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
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
                            captured
                                .lock()
                                .unwrap()
                                .push(String::from_utf8_lossy(&buf[e..e + cl]).to_string());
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

pub fn sse_text(text: &str) -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":text}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":3}})
    )
}

pub fn sse_tool(id: &str, name: &str, args: serde_json::Value) -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments":args.to_string()}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":3}})
    )
}

pub fn write_config(home: &std::path::Path, base_url: &str, mode: &str, extra: &str) {
    let cfg = format!(
        r#"{extra}

[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "{mode}"

[providers.local]
base_url = "{base_url}/v1"
auth = "bearer"
api_key_env = "OMNICODE_SDK_POLICY_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

pub fn harness(home: &std::path::Path, work: &std::path::Path) -> Harness {
    Harness::with_options(HarnessOptions::new(home).with_cwd(work)).unwrap()
}

pub fn write_skill(root: &std::path::Path, name: &str, description: &str) {
    let dir = root.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {description}\n---\n\n# Body\n"),
    )
    .unwrap();
}
