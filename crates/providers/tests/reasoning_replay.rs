//! Reasoning replay per wire (spec 0029b): Anthropic thinking blocks and
//! signatures, OpenAI Chat reasoning dialect, Responses reasoning/compaction
//! items.

use std::sync::{Arc, Mutex};

use omnicode_egress::EgressPolicy;
use omnicode_providers::{
    AuthStyle, Block, Message, MessageOrigin, ModelRequest, Provider, ProviderConfig, Role,
    StopReason, ToolSpec, Wire,
    adapter::assemble,
    anthropic::{AnthropicBodyOptions, messages_body, messages_body_with_options},
    cache_plan::{CachePlan, CacheTtl},
    openai::{chat_body, chat_body_with_reasoning},
    openai_responses::responses_body,
};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn request_with_thinking(model: &str, effort: Option<&str>) -> ModelRequest {
    ModelRequest {
        model: model.into(),
        messages: vec![
            Message::user("hi"),
            Message {
                role: Role::Assistant,
                blocks: vec![
                    Block::Thinking {
                        text: "signed-thought".into(),
                        signature: Some("sig-1".into()),
                    },
                    Block::Thinking {
                        text: "unsigned-thought".into(),
                        signature: None,
                    },
                    Block::Text {
                        text: "answer".into(),
                    },
                ],
                origin: MessageOrigin::User,
            },
        ],
        tools: vec![],
        system: None,
        max_tokens: None,
        effort: effort.map(str::to_string),
        tool_choice: None,
    }
}

fn assistant_thinking_blocks(body: &Value) -> Vec<&Value> {
    body["messages"][1]["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|block| block["type"] == "thinking")
        .collect()
}

#[test]
fn anthropic_thinking_block_policy_and_request_config() {
    // Claude rejects unsigned thinking: only the signed block is replayed.
    let claude = request_with_thinking("claude-sonnet-4-5", None);
    let body = messages_body(&claude);
    let blocks = assistant_thinking_blocks(&body);
    assert_eq!(blocks.len(), 1);
    assert_eq!(blocks[0]["thinking"], "signed-thought");
    assert_eq!(blocks[0]["signature"], "sig-1");

    // Non-Claude Anthropic-compatible backends keep unsigned thinking.
    let other = request_with_thinking("glm-4.6", None);
    let body = messages_body(&other);
    let blocks = assistant_thinking_blocks(&body);
    assert_eq!(blocks.len(), 2);
    assert_eq!(blocks[0]["signature"], "sig-1");
    assert!(blocks[1].get("signature").is_none());
    assert_eq!(blocks[1]["thinking"], "unsigned-thought");

    // Effort maps to an Anthropic thinking budget and bumps max_tokens when
    // needed (max_tokens must exceed budget_tokens).
    let effort = request_with_thinking("claude-sonnet-4-5", Some("high"));
    let body = messages_body(&effort);
    assert_eq!(body["thinking"]["type"], "enabled");
    assert_eq!(body["thinking"]["budget_tokens"], 8192);
    assert!(body["max_tokens"].as_u64().unwrap() > 8192);

    // Adaptive-thinking metadata emits the adaptive config instead.
    let plan = CachePlan::disabled(CacheTtl::FiveMinutes);
    let body = messages_body_with_options(
        &effort,
        &plan,
        AnthropicBodyOptions {
            adaptive_thinking: true,
        },
    );
    assert_eq!(body["thinking"]["type"], "adaptive");
    assert_eq!(body["thinking"]["display"], "summarized");
}

#[test]
fn openai_chat_replays_thinking_and_auto_enables_effort() {
    let request = request_with_thinking("deepseek-reasoner", None);
    let body = chat_body(&request);
    let assistant = &body["messages"][1];
    assert_eq!(
        assistant["reasoning_content"],
        "signed-thoughtunsigned-thought"
    );
    // History with thinking auto-enables reasoning_effort when unset.
    assert_eq!(body["reasoning_effort"], "medium");

    // Explicit reasoning key switches the outbound dialect.
    let body = chat_body_with_reasoning(&request, Some("reasoning"));
    assert_eq!(
        body["messages"][1]["reasoning"],
        "signed-thoughtunsigned-thought"
    );
    assert!(body["messages"][1].get("reasoning_content").is_none());

    // Explicit "off" suppresses the auto-enable.
    let off = request_with_thinking("deepseek-reasoner", Some("off"));
    let body = chat_body(&off);
    assert!(body.get("reasoning_effort").is_none());
}

async fn serve_sse(captured: Arc<Mutex<Vec<String>>>) -> String {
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
                captured
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf).to_string());
                let sse = concat!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n",
                    "data: {\"choices\":[{\"delta\":{\"reasoning_details\":[{\"type\":\"reasoning.text\",\"text\":\"wire-thought\"}]}}]}\n\n",
                    "data: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\n",
                    "data: [DONE]\n\n"
                );
                let _ = sock.write_all(sse.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

fn request_body(raw: &str) -> Value {
    let (_, body) = raw.split_once("\r\n\r\n").unwrap_or((raw, ""));
    serde_json::from_str(body).expect("request body")
}

#[tokio::test]
async fn openai_chat_observes_peer_reasoning_dialect_for_replay() {
    let captured = Arc::new(Mutex::new(Vec::new()));
    let base = serve_sse(captured.clone()).await;
    let provider = Provider::new(
        ProviderConfig {
            id: "local".into(),
            base_url: base,
            wire: Wire::OpenAiChat,
            auth: AuthStyle::Bearer,
            header: None,
            api_key: Some("k".into()),
            api_keys: Vec::new(),
            custom_headers: Vec::new(),
        },
        EgressPolicy::local(),
    )
    .unwrap();
    let request = ModelRequest {
        model: "reasoner".into(),
        messages: vec![
            Message::user("hi"),
            Message {
                role: Role::Assistant,
                blocks: vec![
                    Block::Thinking {
                        text: "old".into(),
                        signature: None,
                    },
                    Block::Text {
                        text: "done".into(),
                    },
                ],
                origin: MessageOrigin::User,
            },
            Message::user("again"),
        ],
        tools: vec![ToolSpec {
            name: "Read".into(),
            description: "read".into(),
            parameters: json!({"type": "object"}),
        }],
        system: None,
        max_tokens: None,
        effort: None,
        tool_choice: None,
    };
    let first = provider.stream(&request).await.unwrap();
    let response = assemble(&first);
    assert_eq!(response.thinking, "wire-thought");
    assert_eq!(response.text, "ok");
    assert_eq!(response.stop, StopReason::EndTurn);

    let _second = provider.stream(&request).await.unwrap();
    let captured = captured.lock().unwrap();
    assert_eq!(captured.len(), 2);
    let first_body = request_body(&captured[0]);
    let second_body = request_body(&captured[1]);
    let first_assistant = &first_body["messages"][1];
    let second_assistant = &second_body["messages"][1];
    assert_eq!(first_assistant["reasoning_content"], "old");
    assert_eq!(second_assistant["reasoning_details"], "old");
    assert!(second_assistant.get("reasoning_content").is_none());
}

#[test]
fn responses_replays_reasoning_items_and_compaction_seam() {
    let mut request = request_with_thinking("gpt-5", None);
    request.messages[1].blocks.push(Block::Compaction {
        id: "cmp_1".into(),
        encrypted_content: "enc-compact".into(),
    });
    let body = responses_body(&request);
    let input = body["input"].as_array().unwrap();
    let reasoning: Vec<&Value> = input
        .iter()
        .filter(|item| item["type"] == "reasoning")
        .collect();
    assert_eq!(reasoning.len(), 2);
    assert_eq!(reasoning[0]["summary"][0]["text"], "signed-thought");
    assert_eq!(reasoning[0]["encrypted_content"], "sig-1");
    assert_eq!(reasoning[1]["summary"][0]["text"], "unsigned-thought");
    assert!(reasoning[1].get("encrypted_content").is_none());
    let compaction = input
        .iter()
        .find(|item| item["type"] == "compaction")
        .expect("compaction item replayed");
    assert_eq!(compaction["id"], "cmp_1");
    assert_eq!(compaction["encrypted_content"], "enc-compact");
}
