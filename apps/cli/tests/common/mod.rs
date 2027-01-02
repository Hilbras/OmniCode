//! Shared mock OpenAI-compatible provider + CLI runner for prompt-mode tests
//! (spec 0027b).

#![allow(dead_code)]

pub mod http;

use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct MockProvider {
    pub url: String,
    requests: Arc<Mutex<Vec<serde_json::Value>>>,
}

impl MockProvider {
    /// Start a one-shot SSE provider that serves `responses` in order and
    /// records every JSON request body.
    pub fn start(responses: Vec<String>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock provider");
        let addr = listener.local_addr().expect("addr");
        let queue = Arc::new(Mutex::new(responses));
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { continue };
                let queue = queue.clone();
                let recorded = recorded.clone();
                std::thread::spawn(move || {
                    let Some(body) = read_request(&mut stream) else {
                        return;
                    };
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&body) {
                        recorded.lock().unwrap().push(value);
                    }
                    let response_body = {
                        let mut queue = queue.lock().unwrap();
                        if queue.is_empty() {
                            String::new()
                        } else {
                            queue.remove(0)
                        }
                    };
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{response_body}"
                    );
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.flush();
                });
            }
        });
        Self {
            url: format!("http://{addr}"),
            requests,
        }
    }

    pub fn requests(&self) -> Vec<serde_json::Value> {
        self.requests.lock().unwrap().clone()
    }

    /// All recorded request bodies serialized, for quick substring checks.
    pub fn request_text(&self) -> String {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .map(|value| value.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

fn read_request(stream: &mut std::net::TcpStream) -> Option<String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let mut head_end = None;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if head_end.is_none() {
            head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
        }
        if let Some(end) = head_end {
            let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
            let content_length = head
                .lines()
                .find_map(|line| {
                    line.strip_prefix("content-length:")
                        .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                })
                .unwrap_or(0);
            if buf.len() >= end + content_length {
                return Some(String::from_utf8_lossy(&buf[end..end + content_length]).to_string());
            }
        }
    }
    None
}

pub fn sse(chunks: &[serde_json::Value]) -> String {
    let mut body = String::new();
    for chunk in chunks {
        body.push_str(&format!("data: {chunk}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    body
}

pub fn text_step(text: &str) -> String {
    sse(&[
        serde_json::json!({"choices":[{"delta":{"content":text}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

pub fn tool_call_step(id: &str, name: &str, args: serde_json::Value) -> String {
    sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments":args.to_string()}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

/// Write a config pointing provider `local` at the mock; permission mode stays
/// `manual` so prompt mode's own Never-Ask default is what lets tools run.
pub fn write_config(home: &Path, provider_url: &str) {
    std::fs::create_dir_all(home).expect("home dir");
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "manual"

[background]
print_background_mode = "exit"

[providers.local]
base_url = "{provider_url}"
auth = "bearer"
api_key_env = "OMNICODE_TEST_KEY"
models = ["test-model", "other-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).expect("write config");
}

/// Config for a local mock provider with `auth = "none"` (daemon live tests).
pub fn write_local_config(home: &Path, provider_url: &str, mode: &str) {
    std::fs::create_dir_all(home).expect("home dir");
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "{mode}"

[providers.local]
base_url = "{provider_url}/v1"
auth = "none"
wire = "openai-chat"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).expect("write config");
}

/// Run the CLI binary against a temp home, optionally feeding stdin.
pub fn run_cli(home: &Path, work: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_omnicode"));
    command
        .arg("--home")
        .arg(home)
        .arg("--cwd")
        .arg(work)
        .args(args)
        .env("OMNICODE_TEST_KEY", "sk-test")
        .env_remove("OMNICODE_HOME")
        .env_remove("OMNICODE_MANAGED_CONFIG")
        .env_remove("OMNICODE_MODEL_OUTPUT_FORMAT")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if stdin.is_some() {
        command.stdin(Stdio::piped());
    } else {
        command.stdin(Stdio::null());
    }
    let mut child = command.spawn().expect("spawn omnicode");
    if let Some(input) = stdin {
        let mut pipe = child.stdin.take().expect("stdin pipe");
        pipe.write_all(input.as_bytes()).expect("write stdin");
    }
    wait_with_timeout(child)
}

fn wait_with_timeout(mut child: Child) -> Output {
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() > Duration::from_secs(30) {
                    let _ = child.kill();
                    panic!("omnicode did not exit within 30s");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(error) => panic!("wait failed: {error}"),
        }
    }
    child.wait_with_output().expect("collect output")
}

pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}
