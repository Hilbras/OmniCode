//! Vertex AI adapter fixture (spec 0029b): URL building with env
//! coordinates, API-key header, request shape and SSE parsing.
//!
//! Single test in this binary so process env mutation cannot race.

use std::sync::{Arc, Mutex};

use omnicode_egress::EgressPolicy;
use omnicode_providers::{
    AuthStyle, Message, ModelRequest, Provider, ProviderConfig, StopReason, Wire, adapter::assemble,
};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const GOOGLE_RESPONSE: &str = include_str!("fixtures/google_response.sse");

struct EnvGuard(Vec<(&'static str, Option<String>)>);

impl EnvGuard {
    fn capture(keys: &[&'static str]) -> Self {
        Self(
            keys.iter()
                .map(|key| (*key, std::env::var(key).ok()))
                .collect(),
        )
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (key, value) in &self.0 {
            // SAFETY: only this single test in the binary mutates these env vars.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

async fn serve(response_body: &'static str, captured: Arc<Mutex<Vec<String>>>) -> String {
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
                captured.lock().unwrap().push(raw);
                let is_sse = response_body.starts_with("data:");
                let content_type = if is_sse {
                    "text/event-stream"
                } else {
                    "application/json"
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nConnection: close\r\n\r\n{response_body}"
                );
                let _ = sock.write_all(response.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn vertex_fixture_urls_auth_body_and_model_listing() {
    let keys = [
        "GOOGLE_CLOUD_PROJECT",
        "GOOGLE_CLOUD_LOCATION",
        "VERTEX_PROJECT",
        "VERTEX_LOCATION",
    ];
    let _guard = EnvGuard::capture(&keys);
    for key in &keys {
        // SAFETY: single test in this binary.
        unsafe { std::env::remove_var(key) };
    }
    // Missing project is a typed config error.
    let err = omnicode_providers::vertex::stream_url(
        "https://us-central1-aiplatform.googleapis.com",
        "gemini-2.5-pro",
    )
    .unwrap_err();
    assert!(err.to_string().contains("GOOGLE_CLOUD_PROJECT"), "{err}");

    // SAFETY: single test in this binary.
    unsafe {
        std::env::set_var("GOOGLE_CLOUD_PROJECT", "proj");
        std::env::set_var("GOOGLE_CLOUD_LOCATION", "us-central1");
    }
    assert_eq!(
        omnicode_providers::vertex::stream_url(
            "https://us-central1-aiplatform.googleapis.com",
            "gemini-2.5-pro",
        )
        .unwrap(),
        "https://us-central1-aiplatform.googleapis.com/v1/projects/proj/locations/us-central1/publishers/google/models/gemini-2.5-pro:streamGenerateContent?alt=sse"
    );
    // Location is inferred from a regional host when unset.
    // SAFETY: single test in this binary.
    unsafe { std::env::remove_var("GOOGLE_CLOUD_LOCATION") };
    assert_eq!(
        omnicode_providers::vertex::stream_url(
            "https://europe-west4-aiplatform.googleapis.com",
            "models/gemini-2.5-pro",
        )
        .unwrap(),
        "https://europe-west4-aiplatform.googleapis.com/v1/projects/proj/locations/europe-west4/publishers/google/models/gemini-2.5-pro:streamGenerateContent?alt=sse"
    );
    // A full endpoint base URL passes through unchanged.
    let direct = "https://proxy.test/v1/projects/p/locations/l/publishers/google/models/m:streamGenerateContent?alt=sse";
    assert_eq!(
        omnicode_providers::vertex::stream_url(direct, "ignored").unwrap(),
        direct
    );
    // SAFETY: single test in this binary.
    unsafe { std::env::set_var("GOOGLE_CLOUD_LOCATION", "us-central1") };

    let captured = Arc::new(Mutex::new(Vec::new()));
    let base = serve(GOOGLE_RESPONSE, captured.clone()).await;
    let provider = Provider::new(
        ProviderConfig {
            id: "vertex".into(),
            base_url: base,
            wire: Wire::VertexAi,
            auth: AuthStyle::CustomHeader,
            header: Some("x-goog-api-key".into()),
            api_key: Some("vertex-key".into()),
            api_keys: Vec::new(),
            custom_headers: Vec::new(),
        },
        EgressPolicy::local(),
    )
    .unwrap();
    let request = ModelRequest {
        model: "gemini-2.5-pro".into(),
        messages: vec![Message::user("hello")],
        tools: Vec::new(),
        system: Some("sys".into()),
        max_tokens: Some(128),
        effort: None,
        tool_choice: None,
    };
    let events = provider.stream(&request).await.unwrap();
    let response = assemble(&events);
    assert_eq!(response.text, "Gemini");
    assert_eq!(response.thinking, "hmm");
    assert_eq!(response.thinking_signature.as_deref(), Some("gsig"));
    assert_eq!(response.stop, StopReason::EndTurn);
    let raw = captured.lock().unwrap()[0].clone();
    assert!(
        raw.starts_with(
            "POST /v1/projects/proj/locations/us-central1/publishers/google/models/gemini-2.5-pro:streamGenerateContent?alt=sse HTTP/1.1"
        ),
        "{raw}"
    );
    assert!(
        raw.to_ascii_lowercase()
            .contains("x-goog-api-key: vertex-key"),
        "{raw}"
    );
    assert!(raw.contains("\"contents\""), "{raw}");
    assert!(raw.contains("\"systemInstruction\""), "{raw}");

    // `/models` listing strips the publisher prefix.
    let list_body = r#"{"models":[{"name":"publishers/google/models/gemini-2.5-pro"},{"name":"publishers/google/models/gemini-2.5-flash"}]}"#;
    let captured = Arc::new(Mutex::new(Vec::new()));
    let base = serve(list_body, captured.clone()).await;
    let provider = Provider::new(
        ProviderConfig {
            id: "vertex".into(),
            base_url: base,
            wire: Wire::VertexAi,
            auth: AuthStyle::CustomHeader,
            header: Some("x-goog-api-key".into()),
            api_key: Some("vertex-key".into()),
            api_keys: Vec::new(),
            custom_headers: Vec::new(),
        },
        EgressPolicy::local(),
    )
    .unwrap();
    let models = provider.list_models().await.unwrap();
    assert_eq!(models, vec!["gemini-2.5-pro", "gemini-2.5-flash"]);
    let raw = captured.lock().unwrap()[0].clone();
    assert!(
        raw.starts_with(
            "GET /v1/projects/proj/locations/us-central1/publishers/google/models HTTP/1.1"
        ),
        "{raw}"
    );
}
