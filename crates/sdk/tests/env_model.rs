//! `OMNICODE_MODEL_*` env-synthesized provider end-to-end (spec 0029b).
//!
//! Single test in this binary so process env mutation cannot race.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use omnicode_config::Config;
use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

fn sse_text(text: &str) -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices": [{"delta": {"content": text}}]}),
        serde_json::json!({
            "choices": [{"delta": {}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 8, "completion_tokens": 3},
        })
    )
}

fn serve_text(text: &str) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    let body = sse_text(text);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut head_end = None;
            while let Ok(n) = stream.read(&mut chunk) {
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
                        break;
                    }
                }
            }
            captured
                .lock()
                .unwrap()
                .push(String::from_utf8_lossy(&buf).to_string());
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    (format!("http://{addr}"), requests)
}

struct EnvGuard(Vec<(&'static str, Option<String>)>);

impl EnvGuard {
    fn capture() -> Self {
        const KEYS: &[&str] = &[
            "OMNICODE_MODEL_NAME",
            "OMNICODE_MODEL_API_KEY",
            "OMNICODE_MODEL_PROVIDER_TYPE",
            "OMNICODE_MODEL_BASE_URL",
            "OMNICODE_MODEL_MAX_CONTEXT_SIZE",
            "OMNICODE_MODEL_MAX_OUTPUT_SIZE",
            "OMNICODE_MODEL_CAPABILITIES",
            "OMNICODE_MODEL_DISPLAY_NAME",
            "OMNICODE_MODEL_REASONING_KEY",
            "OMNICODE_MODEL_ADAPTIVE_THINKING",
            "OMNICODE_MODEL_THINKING_EFFORT",
        ];
        Self(
            KEYS.iter()
                .map(|key| (*key, std::env::var(key).ok()))
                .collect(),
        )
    }

    fn clear() {
        const KEYS: &[&str] = &[
            "OMNICODE_MODEL_NAME",
            "OMNICODE_MODEL_API_KEY",
            "OMNICODE_MODEL_PROVIDER_TYPE",
            "OMNICODE_MODEL_BASE_URL",
            "OMNICODE_MODEL_MAX_CONTEXT_SIZE",
            "OMNICODE_MODEL_MAX_OUTPUT_SIZE",
            "OMNICODE_MODEL_CAPABILITIES",
            "OMNICODE_MODEL_DISPLAY_NAME",
            "OMNICODE_MODEL_REASONING_KEY",
            "OMNICODE_MODEL_ADAPTIVE_THINKING",
            "OMNICODE_MODEL_THINKING_EFFORT",
        ];
        for key in KEYS {
            // SAFETY: single test in this binary.
            unsafe { std::env::remove_var(key) };
        }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, value) in &self.0 {
            // SAFETY: single test in this binary.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

fn request_body(raw: &str) -> serde_json::Value {
    let (_, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
    serde_json::from_str(body).expect("request body JSON")
}

#[test]
fn env_model_prompt_override_precedence_and_no_config_write() {
    let _guard = EnvGuard::capture();
    EnvGuard::clear();
    let (env_url, env_requests) = serve_text("env-answer");
    let (config_url, config_requests) = serve_text("override-answer");

    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let config_text = format!(
        r#"
[permissions]
mode = "yolo"

[model]
provider = "local"
model = "local/configured-model"
effort = "low"
context_window = 100000

[providers.local]
base_url = "{config_url}/v1"
auth = "none"
wire = "openai-chat"
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), &config_text).unwrap();

    // SAFETY: single test in this binary.
    unsafe {
        std::env::set_var("OMNICODE_MODEL_NAME", "env-model");
        std::env::set_var("OMNICODE_MODEL_API_KEY", "env-secret-key");
        std::env::set_var("OMNICODE_MODEL_PROVIDER_TYPE", "openai");
        std::env::set_var("OMNICODE_MODEL_BASE_URL", format!("{env_url}/v1"));
        std::env::set_var("OMNICODE_MODEL_MAX_CONTEXT_SIZE", "123456");
        std::env::set_var("OMNICODE_MODEL_MAX_OUTPUT_SIZE", "4321");
        std::env::set_var("OMNICODE_MODEL_CAPABILITIES", "image_in, thinking");
        std::env::set_var("OMNICODE_MODEL_THINKING_EFFORT", "high");
        std::env::set_var("OMNICODE_MODEL_DISPLAY_NAME", "Env Model");
        std::env::set_var("OMNICODE_MODEL_REASONING_KEY", "reasoning_content");
        std::env::set_var("OMNICODE_MODEL_ADAPTIVE_THINKING", "true");
    }

    // In-memory overlay populates the env provider/model and metadata.
    let config: Config = omnicode_config::parse_toml(&config_text).unwrap();
    let effective = omnicode_config::apply_env_model(&config).unwrap();
    assert_eq!(effective.model.provider, "__omnicode_env__");
    assert_eq!(effective.model.model, "env-model");
    assert_eq!(effective.model.effort, "high");
    let runtime =
        omnicode_sdk::runtime_config::resolve_runtime(&effective, &home, &effective.model.model)
            .unwrap();
    assert_eq!(runtime.provider.id, "__omnicode_env__");
    assert_eq!(runtime.model, "env-model");
    assert_eq!(runtime.provider.base_url, format!("{env_url}/v1"));
    assert_eq!(runtime.model_info.context_window, Some(123_456));
    assert_eq!(runtime.model_info.max_output, Some(4_321));
    assert_eq!(runtime.model_info.display_name, "Env Model");
    assert_eq!(
        runtime.model_info.reasoning_key.as_deref(),
        Some("reasoning_content")
    );
    assert_eq!(runtime.model_info.adaptive_thinking, Some(true));
    assert_eq!(runtime.effort, "high");
    assert!(runtime.model_info.capabilities.image_in && runtime.model_info.thinking);

    // No `-m`: env model drives the turn with its max output/effort and key.
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("env model").unwrap();
    let turn = handle.prompt("hello env").unwrap();
    assert!(
        turn.events
            .iter()
            .any(|event| event.kind == "assistant_message" && event.payload["text"] == "env-answer"),
        "env provider should answer: {turn:?}"
    );
    {
        let requests = env_requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let raw = &requests[0];
        assert!(
            raw.to_ascii_lowercase()
                .contains("authorization: bearer env-secret-key"),
            "{raw}"
        );
        let body = request_body(raw);
        assert_eq!(body["model"], "env-model");
        assert_eq!(body["max_tokens"], 4321);
        assert_eq!(body["reasoning_effort"], "high");
    }

    // Explicit `-m`/session model override wins over the env model.
    handle.set_model_override(Some("local/configured-model".into()));
    let turn = handle.prompt("hello override").unwrap();
    assert!(
        turn.events
            .iter()
            .any(|event| event.kind == "assistant_message"
                && event.payload["text"] == "override-answer"),
        "explicit model override should answer: {turn:?}"
    );
    assert_eq!(
        env_requests.lock().unwrap().len(),
        1,
        "env provider not called again"
    );
    {
        let requests = config_requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        let body = request_body(&requests[0]);
        assert_eq!(body["model"], "configured-model");
        assert!(
            requests[0]
                .to_ascii_lowercase()
                .find("authorization:")
                .is_none()
        );
    }

    // The overlay never writes back to config.toml.
    assert_eq!(
        std::fs::read_to_string(home.join("config.toml")).unwrap(),
        config_text
    );

    // Missing API key is a startup error.
    // SAFETY: single test in this binary.
    unsafe { std::env::remove_var("OMNICODE_MODEL_API_KEY") };
    let err = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).err();
    let err = err.expect("missing env API key fails startup");
    assert!(
        err.message.contains("OMNICODE_MODEL_API_KEY"),
        "{}",
        err.message
    );
}
