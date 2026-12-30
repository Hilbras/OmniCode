//! Managed provider auth wiring in the SDK runtime (spec 0029a).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};

use omnicode_auth::device::now_secs;
use omnicode_auth::{ManagedAccount, TokenInfo, TokenStorage};
use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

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

struct Server {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

fn serve(responses: Vec<String>) -> Server {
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
                    sse_text("ok")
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
    Server {
        url: format!("http://{addr}"),
        requests,
    }
}

fn write_config(home: &std::path::Path, base_url: &str) {
    let cfg = format!(
        r#"
[model]
provider = "managed:omnicode"
model = "test-model"
effort = "medium"
context_window = 200000

[permissions]
mode = "yolo"

[providers."managed:omnicode"]
base_url = "{base_url}/v1"
auth = "bearer"
wire = "openai-chat"
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

#[test]
fn managed_provider_sends_oauth_token_then_api_key() {
    let server = serve(vec![sse_text("first answer"), sse_text("second answer")]);
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_config(&home, &server.url);
    TokenStorage::new(&home)
        .save(
            "omnicode",
            &TokenInfo {
                access_token: "tok-managed".into(),
                refresh_token: "refresh-1".into(),
                expires_at: now_secs() + 3_600,
                scope: "openid".into(),
                token_type: "Bearer".into(),
                expires_in: 3_600,
            },
        )
        .unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("managed token").unwrap();
    let turn = handle.prompt("hello").unwrap();
    assert!(
        turn.events
            .iter()
            .any(|event| event.kind == "assistant_message"),
        "model call succeeded with the managed OAuth token"
    );
    {
        let requests = server.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(
            requests[0]
                .to_ascii_lowercase()
                .contains("authorization: bearer tok-managed"),
            "request must carry the stored OAuth token: {}",
            &requests[0][..requests[0].len().min(400)]
        );
    }

    let account =
        ManagedAccount::with_endpoints(&home, "http://127.0.0.1:9", format!("{}/v1", server.url));
    account.login_api_key("sk-managed-key").unwrap();
    assert!(TokenStorage::new(&home).load("omnicode").unwrap().is_none());
    let handle = harness.create_session("managed key").unwrap();
    let turn = handle.prompt("again").unwrap();
    assert!(
        turn.events
            .iter()
            .any(|event| event.kind == "assistant_message")
    );
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(
        requests[1]
            .to_ascii_lowercase()
            .contains("authorization: bearer sk-managed-key"),
        "API-key login must drive the managed provider"
    );
}

#[test]
fn managed_provider_without_credentials_reports_login_hint() {
    let server = serve(vec![]);
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_config(&home, &server.url);
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("managed missing").unwrap();
    let err = handle.prompt("hello").unwrap_err();
    let message = err.to_string();
    assert!(
        message.contains("omnicode login"),
        "missing managed credentials hint: {message}"
    );
}
