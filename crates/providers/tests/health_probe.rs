//! Live mock-server health probe tests (spec 0046b).

use std::sync::Arc;

use omnicode_egress::EgressPolicy;
use omnicode_providers::{AuthStyle, Provider, ProviderConfig, Wire};

fn serve(handler: Arc<dyn Fn(String) -> String + Send + Sync>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let handler = handler.clone();
            std::thread::spawn(move || {
                use std::io::{Read, Write};
                let mut buf = [0u8; 4096];
                let Ok(n) = stream.read(&mut buf) else { return };
                let request = String::from_utf8_lossy(&buf[..n]).to_string();
                let response = handler(request);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    format!("http://{addr}")
}

fn http_response(status: &str, headers: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn provider_config(id: &str, base_url: &str, key: &str) -> ProviderConfig {
    ProviderConfig {
        id: id.into(),
        base_url: base_url.into(),
        wire: Wire::OpenAiChat,
        auth: AuthStyle::Bearer,
        header: None,
        api_key: Some(key.into()),
        api_keys: vec![key.into()],
        custom_headers: Vec::new(),
    }
}

#[tokio::test]
async fn health_probe_reports_healthy_unhealthy_and_redacts_errors() {
    let base = serve(Arc::new(|req| {
        if req.starts_with("GET /ok/") {
            http_response("200 OK", "", r#"{"data":[{"id":"m1"}]}"#)
        } else {
            http_response(
                "503 Service Unavailable",
                "",
                r#"{"error":"down sk-probe-secret-abc"}"#,
            )
        }
    }));
    let ok = Provider::new(
        provider_config("health-ok", &format!("{base}/ok/v1"), "sk-probe-secret-abc"),
        EgressPolicy::local(),
    )
    .unwrap();
    let probe = ok.probe_health(2_000).await;
    assert!(probe.healthy, "{probe:?}");
    assert!(probe.error.is_none());

    let bad = Provider::new(
        provider_config(
            "health-bad",
            &format!("{base}/bad/v1"),
            "sk-probe-secret-abc",
        ),
        EgressPolicy::local(),
    )
    .unwrap();
    let probe = bad.probe_health(2_000).await;
    assert!(!probe.healthy, "{probe:?}");
    let error = probe.error.unwrap_or_default();
    assert!(error.contains("503"), "{error}");
    assert!(!error.contains("sk-probe-secret-abc"), "{error}");
}
