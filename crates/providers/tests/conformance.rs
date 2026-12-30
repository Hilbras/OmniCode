//! Per-wire protocol conformance fixtures (spec 0029b): request body shape
//! and SSE response parsing for each supported wire. A fixture mismatch fails
//! loudly instead of silently falling back.

use std::sync::{Arc, Mutex};

use omnicode_egress::EgressPolicy;
use omnicode_providers::{
    AuthStyle, Block, Message, MessageOrigin, ModelRequest, Provider, ProviderConfig, Role,
    StopReason, ToolSpec, Wire, adapter::assemble,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const CHAT_REQUEST: &str = include_str!("fixtures/openai_chat_request.json");
const RESPONSES_REQUEST: &str = include_str!("fixtures/openai_responses_request.json");
const ANTHROPIC_REQUEST: &str = include_str!("fixtures/anthropic_request.json");
const GOOGLE_REQUEST: &str = include_str!("fixtures/google_request.json");
const CHAT_RESPONSE: &str = include_str!("fixtures/openai_chat_response.sse");
const RESPONSES_RESPONSE: &str = include_str!("fixtures/openai_responses_response.sse");
const ANTHROPIC_RESPONSE: &str = include_str!("fixtures/anthropic_response.sse");
const GOOGLE_RESPONSE: &str = include_str!("fixtures/google_response.sse");

fn fixture_request() -> ModelRequest {
    ModelRequest {
        model: "test-model".into(),
        messages: vec![
            Message::user("hello"),
            Message {
                role: Role::Assistant,
                blocks: vec![
                    Block::Thinking {
                        text: "plan".into(),
                        signature: Some("sig-1".into()),
                    },
                    Block::Text { text: "hi".into() },
                    Block::ToolCall {
                        id: "call_1".into(),
                        name: "Read".into(),
                        args: json!({"path": "a.txt"}),
                    },
                ],
                origin: MessageOrigin::User,
            },
            Message {
                role: Role::Tool,
                blocks: vec![Block::ToolResult {
                    call_id: "call_1".into(),
                    name: "Read".into(),
                    content: "contents".into(),
                    is_error: false,
                }],
                origin: MessageOrigin::User,
            },
        ],
        tools: vec![ToolSpec {
            name: "Read".into(),
            description: "Read a file".into(),
            parameters: json!({"type": "object", "properties": {"path": {"type": "string"}}}),
        }],
        system: Some("sys".into()),
        max_tokens: Some(256),
        effort: None,
        tool_choice: None,
    }
}

struct Captured {
    request: String,
}

fn split_request(raw: &str) -> (String, String) {
    let (head, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
    (head.to_string(), body.to_string())
}

async fn serve(body: &'static str, captured: Arc<Mutex<Captured>>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let captured = captured.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                while let Ok(n) = sock.read(&mut chunk).await {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    let head = String::from_utf8_lossy(&buf).to_ascii_lowercase();
                    if let Some(pos) = head.find("\r\n\r\n") {
                        let cl = head[..pos]
                            .lines()
                            .find_map(|line| {
                                line.strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buf.len() >= pos + 4 + cl {
                            break;
                        }
                    }
                }
                let raw = String::from_utf8_lossy(&buf).to_string();
                captured.lock().unwrap().request = raw;
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
                );
                let _ = sock.write_all(response.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

fn wire_provider(base_url: String, wire: Wire, auth: AuthStyle, header: Option<&str>) -> Provider {
    Provider::new(
        ProviderConfig {
            id: "fixture".into(),
            base_url,
            wire,
            auth,
            header: header.map(str::to_string),
            api_key: Some("fixture-key".into()),
            api_keys: Vec::new(),
            custom_headers: Vec::new(),
        },
        EgressPolicy::local(),
    )
    .unwrap()
}

fn assert_body_matches(captured: &Arc<Mutex<Captured>>, fixture: &str) {
    let raw = captured.lock().unwrap().request.clone();
    let (_, body) = split_request(&raw);
    let actual: Value = serde_json::from_str(&body).expect("request body JSON");
    let expected: Value = serde_json::from_str(fixture).expect("fixture JSON");
    assert_eq!(
        actual, expected,
        "request body diverged from fixture\nraw: {raw}"
    );
}

#[tokio::test]
async fn openai_chat_request_and_sse_match_fixture() {
    let captured = Arc::new(Mutex::new(Captured {
        request: String::new(),
    }));
    let base = serve(CHAT_RESPONSE, captured.clone()).await;
    let provider = wire_provider(base, Wire::OpenAiChat, AuthStyle::Bearer, None);
    let events = provider.stream(&fixture_request()).await.unwrap();
    let response = assemble(&events);
    assert_eq!(response.text, "Hello");
    assert_eq!(response.stop, StopReason::EndTurn);
    assert_eq!(response.usage.input_tokens, 5);
    assert_eq!(response.usage.output_tokens, 2);
    assert_body_matches(&captured, CHAT_REQUEST);
}

#[tokio::test]
async fn openai_responses_request_and_sse_match_fixture() {
    let captured = Arc::new(Mutex::new(Captured {
        request: String::new(),
    }));
    let base = serve(RESPONSES_RESPONSE, captured.clone()).await;
    let provider = wire_provider(base, Wire::OpenAiResponses, AuthStyle::Bearer, None);
    let events = provider.stream(&fixture_request()).await.unwrap();
    let response = assemble(&events);
    assert_eq!(response.text, "Hi");
    assert_eq!(response.thinking, "think");
    assert_eq!(response.thinking_signature.as_deref(), Some("enc_r"));
    assert_eq!(response.compaction_items.len(), 1);
    assert_eq!(response.compaction_items[0].id, "cmp_1");
    assert_eq!(response.usage.input_tokens, 8);
    assert_eq!(response.usage.output_tokens, 3);
    assert_body_matches(&captured, RESPONSES_REQUEST);
}

#[tokio::test]
async fn anthropic_request_and_sse_match_fixture() {
    let captured = Arc::new(Mutex::new(Captured {
        request: String::new(),
    }));
    let base = serve(ANTHROPIC_RESPONSE, captured.clone()).await;
    let provider = wire_provider(base, Wire::Anthropic, AuthStyle::ApiKey, None);
    let events = provider.stream(&fixture_request()).await.unwrap();
    let response = assemble(&events);
    assert_eq!(response.text, "Hi!");
    assert_eq!(response.thinking, "hmm");
    assert_eq!(response.thinking_signature.as_deref(), Some("sig-a"));
    assert_eq!(response.stop, StopReason::EndTurn);
    assert_eq!(response.usage.input_tokens, 9);
    assert_eq!(response.usage.output_tokens, 4);
    assert_eq!(response.usage.cache_read_tokens, 2);
    assert_body_matches(&captured, ANTHROPIC_REQUEST);
}

#[tokio::test]
async fn google_genai_request_and_sse_match_fixture() {
    let captured = Arc::new(Mutex::new(Captured {
        request: String::new(),
    }));
    let base = serve(GOOGLE_RESPONSE, captured.clone()).await;
    let provider = wire_provider(
        base,
        Wire::GoogleGenAi,
        AuthStyle::CustomHeader,
        Some("x-goog-api-key"),
    );
    let events = provider.stream(&fixture_request()).await.unwrap();
    let response = assemble(&events);
    assert_eq!(response.text, "Gemini");
    assert_eq!(response.thinking, "hmm");
    assert_eq!(response.thinking_signature.as_deref(), Some("gsig"));
    assert_eq!(response.stop, StopReason::EndTurn);
    assert_eq!(response.usage.input_tokens, 5);
    assert_eq!(response.usage.output_tokens, 2);
    assert_body_matches(&captured, GOOGLE_REQUEST);
}
