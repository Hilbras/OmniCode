//! End-to-end reasoning replay across SDK turns (spec 0029b): Anthropic
//! thinking signatures and Responses reasoning/compaction items survive the
//! durable assistant_message event and are replayed on the next request.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;
use serde_json::Value;

fn sse(events: &[Value]) -> String {
    let mut out = String::new();
    for event in events {
        out.push_str("data: ");
        out.push_str(&event.to_string());
        out.push_str("\n\n");
    }
    out
}

fn serve_queue(responses: Vec<String>) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = Arc::new(Mutex::new(responses));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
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
            let body = {
                let mut queue = queue.lock().unwrap();
                if queue.is_empty() {
                    sse(&[
                        serde_json::json!({"choices":[{"delta":{"content":"fallback"},"finish_reason":"stop"}]}),
                    ])
                } else {
                    queue.remove(0)
                }
            };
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

fn write_config(home: &std::path::Path, url: &str, wire: &str, model: &str) {
    let cfg = format!(
        r#"
[permissions]
mode = "yolo"

[model]
provider = "local"
model = "local/{model}"

[providers.local]
base_url = "{url}/v1"
auth = "none"
wire = "{wire}"
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

fn request_body(raw: &str) -> Value {
    let (_, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
    serde_json::from_str(body).expect("request body JSON")
}

#[test]
fn anthropic_thinking_signature_persists_and_replays_across_turns() {
    let first = sse(&[
        serde_json::json!({"type":"message_start","message":{"usage":{"input_tokens":6,"output_tokens":0}}}),
        serde_json::json!({"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}),
        serde_json::json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"deep thought"}}),
        serde_json::json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig-xyz"}}),
        serde_json::json!({"type":"content_block_stop","index":0}),
        serde_json::json!({"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}),
        serde_json::json!({"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"first answer"}}),
        serde_json::json!({"type":"content_block_stop","index":1}),
        serde_json::json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":3}}),
    ]);
    let second = sse(&[
        serde_json::json!({"type":"message_start","message":{"usage":{"input_tokens":6,"output_tokens":0}}}),
        serde_json::json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        serde_json::json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"second answer"}}),
        serde_json::json!({"type":"content_block_stop","index":0}),
        serde_json::json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":3}}),
    ]);
    let (url, requests) = serve_queue(vec![first, second]);
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_config(&home, &url, "anthropic", "claude-sonnet-4-5");

    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("reasoning").unwrap();
    let turn = handle.prompt("first").unwrap();
    let assistant = turn
        .events
        .iter()
        .find(|event| event.kind == "assistant_message")
        .unwrap();
    assert_eq!(assistant.payload["thinking"], "deep thought");
    assert_eq!(assistant.payload["thinking_signature"], "sig-xyz");

    let _ = handle.prompt("second").unwrap();
    let captured = requests.lock().unwrap();
    assert_eq!(captured.len(), 2);
    let body = request_body(&captured[1]);
    let assistant_msg = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["role"] == "assistant")
        .expect("assistant message in history");
    let thinking = assistant_msg["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|block| block["type"] == "thinking")
        .expect("thinking block replayed");
    assert_eq!(thinking["thinking"], "deep thought");
    assert_eq!(thinking["signature"], "sig-xyz");
}

#[test]
fn responses_reasoning_and_compaction_items_replay_across_turns() {
    let first = sse(&[
        serde_json::json!({"type":"response.reasoning_summary_text.delta","delta":"native thought"}),
        serde_json::json!({"type":"response.output_text.delta","delta":"first response"}),
        serde_json::json!({"type":"response.output_item.done","item":{"type":"reasoning","summary":[{"type":"summary_text","text":"native thought"}],"encrypted_content":"enc_r"}}),
        serde_json::json!({"type":"response.output_item.done","item":{"type":"compaction","id":"cmp_1","encrypted_content":"enc_c"}}),
        serde_json::json!({"type":"response.completed","response":{"status":"completed","usage":{"input_tokens":7,"output_tokens":3}}}),
    ]);
    let second = sse(&[
        serde_json::json!({"type":"response.output_text.delta","delta":"second response"}),
        serde_json::json!({"type":"response.completed","response":{"status":"completed","usage":{"input_tokens":7,"output_tokens":3}}}),
    ]);
    let (url, requests) = serve_queue(vec![first, second]);
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_config(&home, &url, "openai-responses", "gpt-5");

    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("responses reasoning").unwrap();
    let turn = handle.prompt("first").unwrap();
    let assistant = turn
        .events
        .iter()
        .find(|event| event.kind == "assistant_message")
        .unwrap();
    assert_eq!(assistant.payload["thinking"], "native thought");
    assert_eq!(assistant.payload["thinking_signature"], "enc_r");
    assert_eq!(assistant.payload["compaction_items"][0]["id"], "cmp_1");

    let _ = handle.prompt("second").unwrap();
    let captured = requests.lock().unwrap();
    assert_eq!(captured.len(), 2);
    let body = request_body(&captured[1]);
    let input = body["input"].as_array().unwrap();
    let reasoning = input
        .iter()
        .find(|item| item["type"] == "reasoning")
        .expect("reasoning item replayed");
    assert_eq!(reasoning["summary"][0]["text"], "native thought");
    assert_eq!(reasoning["encrypted_content"], "enc_r");
    let compaction = input
        .iter()
        .find(|item| item["type"] == "compaction")
        .expect("compaction item replayed");
    assert_eq!(compaction["id"], "cmp_1");
    assert_eq!(compaction["encrypted_content"], "enc_c");
}
