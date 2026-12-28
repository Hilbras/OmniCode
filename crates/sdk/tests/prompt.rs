//! SDK prompt wiring: the assembled system prompt (AGENTS.md, SYSTEM.md,
//! identity) reaches the model, and the date reminder is injected when due.

use std::fs;

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

async fn mock_provider_capture(
    responses: Vec<String>,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = std::sync::Arc::new(std::sync::Mutex::new(responses));
    let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let bodies2 = bodies.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let queue = queue.clone();
            let bodies = bodies2.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut end = None;
                while let Ok(n) = sock.read(&mut chunk).await {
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
                            bodies
                                .lock()
                                .unwrap()
                                .push(String::from_utf8_lossy(&buf[e..]).to_string());
                            break;
                        }
                    }
                }
                let body = {
                    let mut q = queue.lock().unwrap();
                    if q.is_empty() {
                        String::new()
                    } else {
                        q.remove(0)
                    }
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
                );
                let _ = sock.write_all(response.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    (format!("http://{addr}"), bodies)
}

fn sse_text(text: &str) -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content": text}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":3}}),
    )
}

/// Encoded reminder opening inside a captured JSON request body.
const REMINDER_MARKER: &str = "<system-reminder>\\nThe current date is ";

fn write_config(home: &std::path::Path, base_url: &str, extra: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "yolo"

[providers.local]
base_url = "{base_url}"
auth = "bearer"
api_key_env = "OMNICODE_SDK_PROMPT_KEY"
models = ["test-model"]
allow_private_network = true
{extra}
"#
    );
    fs::write(home.join("config.toml"), cfg).unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn runtime_prompt_includes_agents_md_identity_and_date_reminder() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::write(work.join("AGENTS.md"), "PROJECT-RULE-ABC").unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_PROMPT_KEY", "sk-local") };
    let (base, bodies) = mock_provider_capture(vec![sse_text("hi")]).await;
    write_config(
        &home,
        &format!("{base}/v1"),
        "[identity]\nname = \"Scout\"\n",
    );
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("prompt").unwrap();
    handle.prompt("hello").unwrap();
    let body = bodies.lock().unwrap().first().cloned().unwrap_or_default();
    assert!(body.contains("You are Scout,"), "{body}");
    assert!(body.contains("PROJECT-RULE-ABC"), "{body}");
    assert!(body.contains("# Project information"), "{body}");
    assert!(body.contains(REMINDER_MARKER), "{body}");
    assert!(body.contains("The current date is 20"), "{body}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn system_md_override_replaces_the_default_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::write(work.join("AGENTS.md"), "PROJECT-RULE-ABC").unwrap();
    fs::write(
        home.join("SYSTEM.md"),
        "CUSTOM-SYSTEM for ${product_name} at ${cwd}",
    )
    .unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_PROMPT_KEY", "sk-local") };
    let (base, bodies) = mock_provider_capture(vec![sse_text("hi")]).await;
    write_config(&home, &format!("{base}/v1"), "");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("override").unwrap();
    handle.prompt("hello").unwrap();
    let body = bodies.lock().unwrap().first().cloned().unwrap_or_default();
    assert!(body.contains("CUSTOM-SYSTEM for OmniCode at"), "{body}");
    assert!(
        !body.contains("PROJECT-RULE-ABC"),
        "override replaced prompt: {body}"
    );
    assert!(!body.contains("# Project information"), "{body}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn date_reminder_is_not_repeated_within_the_same_day() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_PROMPT_KEY", "sk-local") };
    let (base, bodies) = mock_provider_capture(vec![sse_text("one"), sse_text("two")]).await;
    write_config(&home, &format!("{base}/v1"), "");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("dates").unwrap();
    handle.prompt("first").unwrap();
    handle.prompt("second").unwrap();
    let captured = bodies.lock().unwrap().clone();
    assert_eq!(captured.len(), 2);
    assert!(captured[0].contains(REMINDER_MARKER), "{}", captured[0]);
    assert!(
        !captured[1].contains(REMINDER_MARKER),
        "same-day reminder must not repeat: {}",
        captured[1]
    );
}
