//! Egress client tests against a tiny local TCP HTTP server (no external net).

use std::net::SocketAddr;
use std::sync::Arc;

use omnicode_egress::client::headers;
use omnicode_egress::{EgressClient, EgressPolicy};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

/// Start a one-route test server; returns its base URL and a shutdown handle.
async fn serve(handler: fn(&str) -> String) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr: SocketAddr = listener.local_addr().unwrap();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            while let Ok(n) = sock.read(&mut chunk).await {
                if n == 0 {
                    break;
                }
                buf.extend_from_slice(&chunk[..n]);
                if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                    // Read body when a content-length is present.
                    let text = String::from_utf8_lossy(&buf).to_string();
                    let cl = text
                        .lines()
                        .find_map(|l| {
                            l.to_ascii_lowercase()
                                .strip_prefix("content-length:")
                                .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                        })
                        .unwrap_or(0);
                    let head_end = buf.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
                    while buf.len() < head_end + cl {
                        let Ok(n) = sock.read(&mut chunk).await else {
                            break;
                        };
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                    }
                    break;
                }
            }
            let request = String::from_utf8_lossy(&buf).to_string();
            let path = request
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");
            let response = handler(path);
            let _ = sock.write_all(response.as_bytes()).await;
            let _ = sock.shutdown().await;
        }
    });
    (format!("http://{addr}"), handle)
}

#[tokio::test]
async fn post_json_roundtrip_and_status_capture() {
    let (base, server) = serve(|path| match path {
        "/ok" => {
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"ok\":true}".into()
        }
        _ => {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found".into()
        }
    })
    .await;
    let client = EgressClient::new(EgressPolicy::local()).unwrap();
    let h = headers(&[("x-test", "1")]).unwrap();
    let resp = client
        .post_json(&format!("{base}/ok"), &h, &serde_json::json!({"a": 1}))
        .await
        .unwrap();
    assert_eq!(resp.status, 200);
    assert!(resp.ok());
    assert_eq!(resp.json().unwrap()["ok"], true);

    let resp = client
        .get_json(&format!("{base}/missing"), &h)
        .await
        .unwrap();
    assert_eq!(resp.status, 404);
    assert!(!resp.ok());
    server.abort();
}

#[tokio::test]
async fn strict_policy_refuses_local_target() {
    let client = EgressClient::new(EgressPolicy::strict()).unwrap();
    let h = headers(&[]).unwrap();
    let err = client
        .get_json("http://127.0.0.1:9/x", &h)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        omnicode_egress::policy::EgressError::BadScheme(_)
            | omnicode_egress::policy::EgressError::PrivateNetwork(_)
    ));
}

#[tokio::test]
async fn redirect_to_relative_target_is_followed() {
    let (base, server) = serve(|path| match path {
        "/start" => {
            "HTTP/1.1 302 Found\r\nLocation: /final\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
        }
        "/final" => {
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nfinal".into()
        }
        _ => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
    })
    .await;
    let client = EgressClient::new(EgressPolicy::local()).unwrap();
    let h = headers(&[]).unwrap();
    let resp = client.get_json(&format!("{base}/start"), &h).await.unwrap();
    assert_eq!(resp.status, 200);
    assert_eq!(resp.body, "final");
    server.abort();
}

#[tokio::test]
async fn body_limit_is_enforced() {
    let (base, server) = serve(|_| {
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: 64\r\nConnection: close\r\n\r\n{}",
            "x".repeat(64)
        )
    })
    .await;
    let policy = EgressPolicy {
        max_response_bytes: 16,
        ..EgressPolicy::local()
    };
    let client = EgressClient::new(policy).unwrap();
    let h = headers(&[]).unwrap();
    let err = client
        .get_json(&format!("{base}/big"), &h)
        .await
        .unwrap_err();
    assert!(matches!(
        err,
        omnicode_egress::policy::EgressError::BodyTooLarge { limit: 16 }
    ));
    server.abort();
}

#[tokio::test]
async fn sse_stream_decodes_events() {
    let (base, server) = serve(|_| {
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: {\"delta\":\"hi\"}\n\ndata: [DONE]\n\n".into()
    })
    .await;
    let client = EgressClient::new(EgressPolicy::local()).unwrap();
    let h = headers(&[]).unwrap();
    let mut stream = client
        .post_sse(&format!("{base}/sse"), &h, &serde_json::json!({}))
        .await
        .unwrap();
    let first = stream.next_event().await.unwrap().unwrap();
    assert_eq!(first.data, "{\"delta\":\"hi\"}");
    let second = stream.next_event().await.unwrap().unwrap();
    assert!(second.is_done());
    assert!(stream.next_event().await.unwrap().is_none());
    server.abort();
}

#[tokio::test]
async fn sse_non_2xx_returns_http_error_with_excerpt() {
    let (base, server) = serve(|_| {
        "HTTP/1.1 401 Unauthorized\r\nContent-Length: 24\r\nConnection: close\r\n\r\n{\"error\":\"bad key\"}.....".into()
    })
    .await;
    let client = EgressClient::new(EgressPolicy::local()).unwrap();
    let h = headers(&[]).unwrap();
    let err = client
        .post_sse(&format!("{base}/sse"), &h, &serde_json::json!({}))
        .await
        .err()
        .unwrap();
    let msg = err.to_string();
    assert!(msg.contains("401"), "{msg}");
    assert!(msg.contains("bad key"), "{msg}");
    server.abort();
}

/// Silence unused import warning for Arc in some cfgs.
#[allow(dead_code)]
fn _unused(_: Arc<()>) {}
