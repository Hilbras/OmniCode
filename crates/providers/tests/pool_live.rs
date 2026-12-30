//! Live mock-server tests for the credential pool, watchdog and health probe
//! (spec 0046b): rotation, cooldown, 429 backoff, exhaustion redaction.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use omnicode_egress::EgressPolicy;
use omnicode_providers::{
    AuthStyle, Message, ModelRequest, Provider, ProviderConfig, ProviderError, Wire,
    credential_pool::{self, global_pool},
};

type Handler = Arc<dyn Fn(String) -> String + Send + Sync>;

fn serve(handler: Handler) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let seen_clone = seen.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let handler = handler.clone();
            let seen = seen_clone.clone();
            std::thread::spawn(move || {
                use std::io::{Read, Write};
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
                            break;
                        }
                    }
                }
                let request = String::from_utf8_lossy(&buf).to_string();
                seen.lock().unwrap().push(request.clone());
                let response = handler(request);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    (format!("http://{addr}"), seen)
}

fn http_response(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn sse_response(text: &str) -> String {
    let body = format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":text}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":4}})
    );
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn provider_config(id: &str, base_url: &str, keys: &[&str]) -> ProviderConfig {
    ProviderConfig {
        id: id.into(),
        base_url: base_url.into(),
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        header: None,
        api_key: keys.first().map(|key| key.to_string()),
        api_keys: keys.iter().map(|key| key.to_string()).collect(),
        custom_headers: Vec::new(),
    }
}

fn request() -> ModelRequest {
    ModelRequest {
        model: "m".into(),
        messages: vec![Message::user("hi")],
        tools: vec![],
        system: None,
        max_tokens: None,
        effort: None,
        tool_choice: None,
    }
}

#[tokio::test]
async fn rotates_keys_on_429_and_5xx_and_preserves_cooldown_across_calls() {
    let (base, seen) = serve(Arc::new(|req| {
        if req.contains("Bearer sk-key-1") {
            http_response(
                "429 Too Many Requests",
                "Retry-After: 30\r\n",
                r#"{"error":"rate limit"}"#,
            )
        } else if req.contains("Bearer sk-key-2") {
            sse_response("from key2")
        } else {
            http_response("500 Internal Server Error", "", r#"{"error":"no key"}"#)
        }
    }));
    let config = provider_config("pool429", &base, &["sk-key-1", "sk-key-2"]);
    let provider = Provider::new(config.clone(), EgressPolicy::local()).unwrap();
    let response = provider.complete(&request()).await.unwrap();
    assert_eq!(response.text, "from key2");
    {
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 2, "{requests:?}");
        assert!(requests[0].contains("Bearer sk-key-1"), "{}", requests[0]);
        assert!(requests[1].contains("Bearer sk-key-2"), "{}", requests[1]);
    }

    let scope = credential_pool::scope_key("pool429", &base);
    let snapshot = global_pool().snapshot(&scope, credential_pool::now_ms());
    assert_eq!(snapshot.keys.len(), 2);
    assert!(!snapshot.keys[0].available);
    assert_eq!(snapshot.keys[0].failures, 1);
    assert!(snapshot.keys[0].cooldown_remaining_ms > 0);
    assert!(snapshot.keys[1].last_ok_ms.is_some());
    let debug = format!("{snapshot:?}");
    assert!(!debug.contains("sk-key-1") && !debug.contains("sk-key-2"));
    let config_debug = format!("{config:?}");
    assert!(!config_debug.contains("sk-key-1") && !config_debug.contains("sk-key-2"));

    // A fresh provider instance for the same endpoint preserves cooldown and
    // keeps using the healthy key without retrying the cooling key.
    let provider2 = Provider::new(config, EgressPolicy::local()).unwrap();
    let response2 = provider2.complete(&request()).await.unwrap();
    assert_eq!(response2.text, "from key2");
    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 3, "{requests:?}");
    assert!(requests[2].contains("Bearer sk-key-2"), "{}", requests[2]);
}

#[tokio::test]
async fn rotates_to_next_key_on_5xx_and_keeps_key_health() {
    let (base, seen) = serve(Arc::new(|req| {
        if req.contains("Bearer sk-a") {
            http_response("503 Service Unavailable", "", r#"{"error":"down"}"#)
        } else {
            sse_response("ok-b")
        }
    }));
    let config = provider_config("pool503", &base, &["sk-a", "sk-b"]);
    let provider = Provider::new(config, EgressPolicy::local()).unwrap();
    let response = provider.complete(&request()).await.unwrap();
    assert_eq!(response.text, "ok-b");
    let requests = seen.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[0].contains("Bearer sk-a"));
    assert!(requests[1].contains("Bearer sk-b"));
    let scope = credential_pool::scope_key("pool503", &base);
    let snapshot = global_pool().snapshot(&scope, credential_pool::now_ms());
    assert_eq!(snapshot.keys[0].failures, 1);
    assert!(!snapshot.keys[0].available);
    assert!(snapshot.health.and_then(|h| h.last_ok_ms).is_some());
}

#[tokio::test]
async fn rate_limit_backoff_retries_same_key_and_exhaustion_redacts_keys() {
    let rl_hits = Arc::new(Mutex::new(0u32));
    let hits = rl_hits.clone();
    let (base, seen) = serve(Arc::new(move |req| {
        if req.contains("Bearer sk-rl-secret-12345") {
            let mut count = hits.lock().unwrap();
            *count += 1;
            if *count == 1 {
                http_response(
                    "429 Too Many Requests",
                    "",
                    r#"{"error":"rate limited","retry_after_ms":20}"#,
                )
            } else {
                sse_response("after backoff")
            }
        } else {
            http_response(
                "500 Internal Server Error",
                "",
                r#"{"error":"server down for sk-echo-secret-99999"}"#,
            )
        }
    }));
    let started = Instant::now();
    let provider = Provider::new(
        provider_config("poolrl", &base, &["sk-rl-secret-12345"]),
        EgressPolicy::local(),
    )
    .unwrap();
    let response = provider.complete(&request()).await.unwrap();
    assert_eq!(response.text, "after backoff");
    assert!(
        started.elapsed() >= Duration::from_millis(15),
        "backoff should wait before retrying: {:?}",
        started.elapsed()
    );
    {
        let requests = seen.lock().unwrap();
        assert_eq!(requests.len(), 2, "{requests:?}");
        assert!(requests[0].contains("Bearer sk-rl-secret-12345"));
        assert!(requests[1].contains("Bearer sk-rl-secret-12345"));
    }
    let scope = credential_pool::scope_key("poolrl", &base);
    let snapshot = global_pool().snapshot(&scope, credential_pool::now_ms());
    assert!(snapshot.keys[0].available);
    assert_eq!(snapshot.keys[0].failures, 0);

    // Exhaustion: every key fails; error and debug output never leak key values.
    let provider = Provider::new(
        provider_config("poolfail", &base, &["sk-echo-secret-99999"]),
        EgressPolicy::local(),
    )
    .unwrap();
    let error = provider.complete(&request()).await.unwrap_err();
    match &error {
        ProviderError::CredentialPoolExhausted {
            provider,
            attempts,
            retry_after_ms,
            last_error,
        } => {
            assert_eq!(provider, "poolfail");
            assert_eq!(*attempts, 1);
            assert!(retry_after_ms.is_some());
            assert!(last_error.contains("500"), "{last_error}");
            assert!(last_error.contains("[redacted]"), "{last_error}");
        }
        other => panic!("expected pool exhaustion, got {other:?}"),
    }
    let text = error.to_string();
    assert!(!text.contains("sk-echo-secret-99999"), "{text}");
    assert_eq!(
        error.retry_class(),
        omnicode_providers::RetryClass::RateLimit
    );
}

#[tokio::test]
async fn long_retry_after_is_not_waited_out_and_scope_rotation_is_independent() {
    let (base, seen) = serve(Arc::new(|req| {
        if req.contains("Bearer sk-slow") {
            http_response(
                "429 Too Many Requests",
                "",
                r#"{"error":"rate limit","retry_after_ms":60000}"#,
            )
        } else if req.contains("Bearer sk-one") || req.contains("Bearer sk-two") {
            sse_response("ok")
        } else {
            http_response("500 Internal Server Error", "", r#"{"error":"bad"}"#)
        }
    }));
    let provider = Provider::new(
        provider_config("poolslow", &base, &["sk-slow"]),
        EgressPolicy::local(),
    )
    .unwrap();
    let started = Instant::now();
    let error = provider.complete(&request()).await.unwrap_err();
    assert!(matches!(
        error,
        ProviderError::CredentialPoolExhausted { .. }
    ));
    assert!(started.elapsed() < Duration::from_millis(500));

    // Per-call-scope cursors rotate independently through the shared pool.
    let config = provider_config("poolcursor", &base, &["sk-one", "sk-two"]);
    let title = Provider::new(config.clone(), EgressPolicy::local())
        .unwrap()
        .scoped("aux:title");
    let child = Provider::new(config, EgressPolicy::local())
        .unwrap()
        .scoped("child:c1");
    assert!(title.complete(&request()).await.unwrap().text == "ok");
    assert!(title.complete(&request()).await.unwrap().text == "ok");
    assert!(child.complete(&request()).await.unwrap().text == "ok");
    let requests = seen.lock().unwrap();
    let auths: Vec<&str> = requests
        .iter()
        .filter_map(|req| {
            if req.contains("Bearer sk-one") {
                Some("sk-one")
            } else if req.contains("Bearer sk-two") {
                Some("sk-two")
            } else {
                None
            }
        })
        .collect();
    // title calls rotate one -> two; child starts at the first key again.
    assert!(
        auths.ends_with(&["sk-one", "sk-two", "sk-one"]),
        "{auths:?}"
    );
}

#[tokio::test]
async fn watchdog_aborts_a_stalled_stream_with_typed_error() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            std::thread::spawn(move || {
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n";
                let first = "data: {\"choices\":[{\"delta\":{\"content\":\"partial\"}}]}\n\n";
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(first.as_bytes());
                let _ = stream.flush();
                std::thread::sleep(Duration::from_millis(350));
            });
        }
    });
    let base = format!("http://{addr}");
    let provider = Provider::new(
        provider_config("watchdog", &base, &["sk-watch"]),
        EgressPolicy::local(),
    )
    .unwrap()
    .with_stream_timeout(Duration::from_millis(40));
    let started = Instant::now();
    let mut collected = Vec::new();
    let error = provider
        .stream_with(&request(), |event| collected.push(event))
        .await
        .unwrap_err();
    assert!(
        started.elapsed() < Duration::from_millis(300),
        "watchdog should cut the stream early: {:?}",
        started.elapsed()
    );
    assert!(matches!(
        error,
        ProviderError::StreamStalled { timeout_ms: 40 }
    ));
    assert!(error.to_string().contains("stream stalled"));
    assert!(matches!(
        error.retry_class(),
        omnicode_providers::RetryClass::IncompleteStream
    ));
    assert!(!collected.is_empty(), "first delta should be observed");
}
