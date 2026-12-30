//! `OMNICODE_CUSTOM_HEADERS` + per-provider custom headers (spec 0029b).
//!
//! Single test in this binary so process env mutation cannot race.

use std::sync::{Arc, Mutex};

use omnicode_egress::EgressPolicy;
use omnicode_providers::{AuthStyle, Message, ModelRequest, Provider, ProviderConfig, Wire};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct EnvGuard(Option<String>);

impl EnvGuard {
    fn capture() -> Self {
        Self(std::env::var("OMNICODE_CUSTOM_HEADERS").ok())
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        // SAFETY: single test in this binary.
        unsafe {
            match &self.0 {
                Some(value) => std::env::set_var("OMNICODE_CUSTOM_HEADERS", value),
                None => std::env::remove_var("OMNICODE_CUSTOM_HEADERS"),
            }
        }
    }
}

fn config(custom_headers: Vec<(String, String)>) -> ProviderConfig {
    ProviderConfig {
        id: "test".into(),
        base_url: "https://api.example.com/v1".into(),
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        header: None,
        api_key: Some("secret-key".into()),
        api_keys: Vec::new(),
        custom_headers,
    }
}

#[tokio::test]
async fn custom_headers_precedence_and_provider_request_injection() {
    let _guard = EnvGuard::capture();
    // SAFETY: single test in this binary.
    unsafe {
        std::env::set_var(
            "OMNICODE_CUSTOM_HEADERS",
            "X-Env: from-env\nX-Shared: from-env\nno-colon-line\n: skipped",
        );
    }
    let cfg = config(vec![
        ("X-Shared".into(), "from-config".into()),
        ("Authorization".into(), "Bearer should-lose".into()),
    ]);
    let headers = cfg.request_headers().unwrap();
    assert_eq!(headers.get("x-env").unwrap(), "from-env");
    assert_eq!(headers.get("x-shared").unwrap(), "from-config");
    // Auth always overrides custom headers (lowest precedence layer).
    assert_eq!(headers.get("authorization").unwrap(), "Bearer secret-key");
    assert_eq!(headers.get("accept").unwrap(), "application/json");

    // Env headers are re-read per call and absent when unset.
    // SAFETY: single test in this binary.
    unsafe { std::env::remove_var("OMNICODE_CUSTOM_HEADERS") };
    let headers = config(vec![("X-Shared".into(), "from-config".into())])
        .request_headers()
        .unwrap();
    assert!(headers.get("x-env").is_none());
    assert_eq!(headers.get("x-shared").unwrap(), "from-config");

    // End-to-end: headers reach the provider HTTP request.
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let captured = Arc::new(Mutex::new(String::new()));
    let cap = captured.clone();
    tokio::spawn(async move {
        let Ok((mut sock, _)) = listener.accept().await else {
            return;
        };
        let mut buf = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = sock.read(&mut chunk).await.unwrap_or(0);
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&chunk[..n]);
            let text = String::from_utf8_lossy(&buf).to_ascii_lowercase();
            if let Some(pos) = text.find("\r\n\r\n") {
                let cl = text[..pos]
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
        *cap.lock().unwrap() = String::from_utf8_lossy(&buf).to_string();
        let response = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"choices\":[{\"delta\":{\"content\":\"ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
        let _ = sock.write_all(response.as_bytes()).await;
    });
    // SAFETY: single test in this binary.
    unsafe { std::env::set_var("OMNICODE_CUSTOM_HEADERS", "X-Trace: trace-1") };
    let provider = Provider::new(
        ProviderConfig {
            id: "local".into(),
            base_url: format!("http://{addr}"),
            wire: Wire::OpenAiChat,
            auth: AuthStyle::Bearer,
            header: None,
            api_key: Some("k".into()),
            api_keys: Vec::new(),
            custom_headers: vec![("X-Provider".into(), "provider-1".into())],
        },
        EgressPolicy::local(),
    )
    .unwrap();
    let request = ModelRequest {
        model: "m".into(),
        messages: vec![Message::user("hi")],
        tools: Vec::new(),
        system: None,
        max_tokens: None,
        effort: None,
        tool_choice: None,
    };
    let response = provider.complete(&request).await.unwrap();
    assert_eq!(response.text, "ok");
    let raw = captured.lock().unwrap().to_ascii_lowercase();
    assert!(raw.contains("x-trace: trace-1"), "{raw}");
    assert!(raw.contains("x-provider: provider-1"), "{raw}");
    assert!(raw.contains("authorization: bearer k"), "{raw}");
}
