//! Provider adapter tests against a local mock HTTP/SSE server.

use std::sync::{Arc, Mutex};

use omnicode_egress::EgressPolicy;
use omnicode_providers::{
    AuthStyle, Message, ModelRequest, Provider, ProviderConfig, StopReason, Wire,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

type ServerFn = Arc<dyn Fn(String) -> String + Send + Sync>;

async fn serve(handler: ServerFn) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let handler = handler.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut head_end = None;
                while let Ok(n) = sock.read(&mut chunk).await {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if head_end.is_none() {
                        head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
                    }
                    if let Some(end) = head_end {
                        let head = String::from_utf8_lossy(&buf[..end]).to_ascii_lowercase();
                        let cl = head
                            .lines()
                            .find_map(|l| {
                                l.strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        if buf.len() >= end + cl {
                            break;
                        }
                    }
                }
                let request = String::from_utf8_lossy(&buf).to_string();
                let response = handler(request);
                let _ = sock.write_all(response.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

fn sse_response(events: &[&str]) -> String {
    let mut body = String::new();
    for event in events {
        body.push_str("data: ");
        body.push_str(event);
        body.push_str("\n\n");
    }
    format!("HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}")
}

fn local_provider(base_url: String, wire: Wire, auth: AuthStyle) -> Provider {
    Provider::new(
        ProviderConfig {
            id: "test".into(),
            base_url,
            wire,
            auth,
            header: Some("x-goog-api-key".into()),
            api_key: Some("test-key".into()),
            api_keys: Vec::new(),
            custom_headers: Vec::new(),
        },
        EgressPolicy::local(),
    )
    .unwrap()
}

#[tokio::test]
async fn openai_chat_streams_text_tool_call_and_usage() {
    let captured = Arc::new(Mutex::new(String::new()));
    let cap = captured.clone();
    let base = serve(Arc::new(move |req| {
        *cap.lock().unwrap() = req;
        sse_response(&[
            r#"{"choices":[{"delta":{"content":"Hel"}}]}"#,
            r#"{"choices":[{"delta":{"content":"lo"}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_a","function":{"name":"Read","arguments":"{\"path\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a.txt\"}"}}]}}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":12,"completion_tokens":7}}"#,
            "[DONE]",
        ])
    }))
    .await;
    let provider = local_provider(base, Wire::OpenAiChat, AuthStyle::Bearer);
    let request = ModelRequest {
        model: "gpt-5".into(),
        messages: vec![Message::user("hi")],
        tools: vec![omnicode_providers::ToolSpec {
            name: "Read".into(),
            description: "read".into(),
            parameters: serde_json::json!({"type": "object"}),
        }],
        system: Some("sys".into()),
        max_tokens: None,
        effort: None,
        tool_choice: None,
    };
    let events = provider.stream(&request).await.unwrap();
    let response = omnicode_providers::adapter::assemble(&events);
    assert_eq!(response.text, "Hello");
    assert_eq!(response.tool_calls.len(), 1);
    assert_eq!(response.tool_calls[0].name, "Read");
    assert_eq!(response.tool_calls[0].args["path"], "a.txt");
    assert_eq!(response.usage.input_tokens, 12);
    assert_eq!(response.usage.output_tokens, 7);
    assert_eq!(response.stop, StopReason::ToolUse);
    let req = captured.lock().unwrap().clone();
    assert!(req.contains("POST /chat/completions"), "{req}");
    assert!(
        req.to_ascii_lowercase()
            .contains("authorization: bearer test-key"),
        "{req}"
    );
    assert!(req.contains("\"model\":\"gpt-5\""), "{req}");
    assert!(req.contains("\"tools\""), "{req}");
}

#[tokio::test]
async fn anthropic_streams_text_thinking_and_tool_use() {
    let captured = Arc::new(Mutex::new(String::new()));
    let cap = captured.clone();
    let base = serve(Arc::new(move |req| {
        *cap.lock().unwrap() = req;
        sse_response(&[
            r#"{"type":"message_start","message":{"usage":{"input_tokens":9,"cache_read_input_tokens":2}}}"#,
            r#"{"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
            r#"{"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}"#,
            r#"{"type":"content_block_stop","index":0}"#,
            r#"{"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}"#,
            r#"{"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hi!"}}"#,
            r#"{"type":"content_block_stop","index":1}"#,
            r#"{"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"toolu_1","name":"Bash","input":{}}}"#,
            r#"{"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"command\":\"ls\"}"}}"#,
            r#"{"type":"content_block_stop","index":2}"#,
            r#"{"type":"message_delta","delta":{"stop_reason":"tool_use"},"usage":{"output_tokens":4}}"#,
        ])
    }))
    .await;
    let provider = local_provider(base, Wire::Anthropic, AuthStyle::ApiKey);
    let request = ModelRequest {
        model: "claude-sonnet-4-5".into(),
        messages: vec![Message::user("hi")],
        tools: vec![],
        system: Some("be nice".into()),
        max_tokens: Some(100),
        effort: None,
        tool_choice: None,
    };
    let events = provider.stream(&request).await.unwrap();
    let response = omnicode_providers::adapter::assemble(&events);
    assert_eq!(response.text, "Hi!");
    assert_eq!(response.thinking, "hmm");
    assert_eq!(response.tool_calls.len(), 1);
    assert_eq!(response.tool_calls[0].id, "toolu_1");
    assert_eq!(response.tool_calls[0].args["command"], "ls");
    assert_eq!(response.usage.input_tokens, 9);
    assert_eq!(response.usage.output_tokens, 4);
    assert_eq!(response.usage.cache_read_tokens, 2);
    assert_eq!(response.stop, StopReason::ToolUse);
    let req = captured.lock().unwrap().clone();
    assert!(req.contains("POST /v1/messages"), "{req}");
    assert!(
        req.to_ascii_lowercase().contains("x-api-key: test-key"),
        "{req}"
    );
    assert!(
        req.to_ascii_lowercase().contains("anthropic-version:"),
        "{req}"
    );
    assert!(req.contains("\"max_tokens\":100"), "{req}");
}

#[tokio::test]
async fn google_genai_streams_text_and_function_call() {
    let captured = Arc::new(Mutex::new(String::new()));
    let cap = captured.clone();
    let base = serve(Arc::new(move |req| {
        *cap.lock().unwrap() = req;
        sse_response(&[
            r#"{"candidates":[{"content":{"parts":[{"text":"Gem"}]}}]}"#,
            r#"{"candidates":[{"content":{"parts":[{"text":"ini"}]}}]}"#,
            r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"Glob","args":{"pattern":"*.rs"}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":5,"candidatesTokenCount":2}}"#,
        ])
    }))
    .await;
    let provider = local_provider(base, Wire::GoogleGenAi, AuthStyle::CustomHeader);
    let request = ModelRequest {
        model: "gemini-2.5-pro".into(),
        messages: vec![Message::user("hi")],
        tools: vec![],
        system: None,
        max_tokens: None,
        effort: None,
        tool_choice: None,
    };
    let events = provider.stream(&request).await.unwrap();
    let response = omnicode_providers::adapter::assemble(&events);
    assert_eq!(response.text, "Gemini");
    assert_eq!(response.tool_calls.len(), 1);
    assert_eq!(response.tool_calls[0].name, "Glob");
    assert_eq!(response.tool_calls[0].args["pattern"], "*.rs");
    assert_eq!(response.usage.input_tokens, 5);
    assert_eq!(response.usage.output_tokens, 2);
    assert_eq!(response.stop, StopReason::ToolUse);
    let req = captured.lock().unwrap().clone();
    assert!(
        req.contains("/v1beta/models/gemini-2.5-pro:streamGenerateContent?alt=sse"),
        "{req}"
    );
    assert!(
        req.to_ascii_lowercase()
            .contains("x-goog-api-key: test-key"),
        "{req}"
    );
}

#[tokio::test]
async fn http_error_carries_status_and_body_excerpt() {
    let base = serve(Arc::new(|_| {
        "HTTP/1.1 401 Unauthorized\r\nContent-Type: application/json\r\nContent-Length: 24\r\nConnection: close\r\n\r\n{\"error\":\"invalid key\"}..".into()
    }))
    .await;
    let provider = local_provider(base, Wire::OpenAiChat, AuthStyle::Bearer);
    let request = ModelRequest {
        model: "m".into(),
        messages: vec![Message::user("hi")],
        tools: vec![],
        system: None,
        max_tokens: None,
        effort: None,
        tool_choice: None,
    };
    let err = provider.stream(&request).await.unwrap_err();
    let text = err.to_string();
    assert!(text.contains("401"), "{text}");
    assert!(text.contains("invalid key"), "{text}");
}

#[tokio::test]
async fn list_models_reads_openai_and_anthropic_shapes() {
    let base = serve(Arc::new(|req| {
        let body = if req.contains("/models") && req.contains("x-api-key") {
            r#"{"data":[{"id":"claude-a"},{"id":"claude-b"}]}"#
        } else {
            r#"{"data":[{"id":"gpt-a"},{"id":"gpt-b"}]}"#
        };
        format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        )
    }))
    .await;
    let openai = local_provider(base.clone(), Wire::OpenAiChat, AuthStyle::Bearer);
    let models = openai.list_models().await.unwrap();
    assert_eq!(models, vec!["gpt-a", "gpt-b"]);
    let anthropic = local_provider(base, Wire::Anthropic, AuthStyle::ApiKey);
    let models = anthropic.list_models().await.unwrap();
    assert_eq!(models, vec!["claude-a", "claude-b"]);
}
