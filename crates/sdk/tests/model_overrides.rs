//! Model overrides, metadata merge precedence and capability gating in the
//! SDK runtime (spec 0029b).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use omnicode_config::ModelOverrideSection;
use omnicode_providers::ModelCapability;
use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::media_runtime::capabilities_for;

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

fn request_body(raw: &str) -> serde_json::Value {
    let (_, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
    serde_json::from_str(body).expect("request body JSON")
}

#[test]
fn model_overrides_beat_cache_and_reach_provider_request() {
    let (url, requests) = serve_text("override ok");
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(home.join("cache")).unwrap();
    std::fs::create_dir_all(&work).unwrap();

    // Catalog/cache values: context 64000 and video-only media capabilities.
    std::fs::write(
        home.join("cache/models-dev-limits.json"),
        r#"{"local":{"cached-model":64000}}"#,
    )
    .unwrap();
    std::fs::write(
        home.join("cache/models-dev-capabilities.json"),
        r#"{"local":{"cached-model":{"image_in":false,"video_in":true}}}"#,
    )
    .unwrap();

    let config_text = format!(
        r#"
[permissions]
mode = "yolo"

[model]
provider = "local"
model = "local/cached-model"
effort = "low"
context_window = 100000

[providers.local]
base_url = "{url}/v1"
auth = "none"
wire = "openai-chat"
allow_private_network = true

[models."local/cached-model"]
max_context_size = 200000
max_output_size = 321
thinking_effort = "high"
capabilities = ["image_in", "thinking"]
reasoning_key = "reasoning"
adaptive_thinking = true
display_name = "Override Name"
"#
    );
    std::fs::write(home.join("config.toml"), &config_text).unwrap();

    let config = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();
    let runtime =
        omnicode_sdk::runtime_config::resolve_runtime(&config, &home, "local/cached-model")
            .unwrap();
    let info = &runtime.model_info;
    assert_eq!(
        info.context_window,
        Some(200_000),
        "override beats cache/legacy"
    );
    assert_eq!(info.max_output, Some(321));
    assert_eq!(info.thinking_effort.as_deref(), Some("high"));
    assert_eq!(runtime.effort, "high");
    assert_eq!(info.display_name, "Override Name");
    assert_eq!(info.reasoning_key.as_deref(), Some("reasoning"));
    assert_eq!(info.adaptive_thinking, Some(true));
    assert!(info.capabilities.image_in && info.thinking);
    assert!(!info.capabilities.video_in);
    assert_eq!(
        omnicode_sdk::compaction_runtime::window_tokens(&config, &home, "local/cached-model"),
        200_000
    );
    assert_eq!(
        capabilities_for(&home, "local", "cached-model"),
        ModelCapability {
            image_in: true,
            video_in: false,
        }
    );

    // A bare model id in `[models.<alias>]` also resolves.
    let bare: omnicode_config::Config = omnicode_config::parse_toml(
        r#"
[models.bare-model]
max_context_size = 33333
capabilities = ["video_in"]
"#,
    )
    .unwrap();
    let empty = tempfile::tempdir().unwrap();
    let info =
        omnicode_sdk::model_metadata::resolve_for(&bare, empty.path(), "local", "bare-model");
    assert_eq!(info.context_window, Some(33_333));
    assert!(info.capabilities.video_in && !info.capabilities.image_in);

    // Without an override, catalog capabilities apply but heuristic thinking stays.
    let plain: omnicode_config::Config = omnicode_config::parse_toml(
        r#"
[model]
provider = "local"
model = "local/cached-model"
"#,
    )
    .unwrap();
    let info = omnicode_sdk::model_metadata::resolve_for(&plain, &home, "local", "cached-model");
    assert_eq!(info.context_window, Some(64_000));
    assert!(info.capabilities.video_in && !info.capabilities.image_in);
    // Plain config used a different home; verify the override count semantics.
    assert!(config.models.contains_key("local/cached-model"));
    let _ = ModelOverrideSection::default();

    // End-to-end: max_output and thinking_effort reach the model request.
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("overrides").unwrap();
    let turn = handle.prompt("hello").unwrap();
    assert!(
        turn.events.iter().any(
            |event| event.kind == "assistant_message" && event.payload["text"] == "override ok"
        )
    );
    let captured = requests.lock().unwrap();
    assert_eq!(captured.len(), 1);
    let body = request_body(&captured[0]);
    assert_eq!(body["model"], "cached-model");
    assert_eq!(body["max_tokens"], 321);
    assert_eq!(body["reasoning_effort"], "high");
}
