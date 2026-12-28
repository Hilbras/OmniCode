//! Live TUI AskUserQuestion flow against a mock OpenAI-compatible SSE server.

use std::sync::Arc;
use std::time::{Duration, Instant};

use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter};
use omnicode_tui::state::AppState;

// --- live TUI flow against a mock OpenAI-compatible SSE server ---

fn serve(responses: Vec<String>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = Arc::new(std::sync::Mutex::new(responses));
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let queue = queue.clone();
            std::thread::spawn(move || {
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
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    format!("http://{addr}")
}

fn sse(chunks: &[serde_json::Value]) -> String {
    let mut body = String::new();
    for c in chunks {
        body.push_str(&format!("data: {c}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    body
}

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn screen(app: &App) -> String {
    app.render_lines(100, 34)
        .iter()
        .map(|l| {
            l.spans
                .iter()
                .map(|s| s.content.clone())
                .collect::<String>()
                + "\n"
        })
        .collect()
}

fn wait_until(app: &mut App, timeout: Duration, mut pred: impl FnMut(&App) -> bool) -> bool {
    let start = Instant::now();
    let mut now = 1_000u64;
    while start.elapsed() < timeout {
        now += 40;
        app.tick(now);
        if pred(app) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
    false
}

#[test]
fn live_ask_user_question_shows_dialog_and_returns_answer() {
    let env_name = "OMNICODE_TUI_ASK_KEY";
    unsafe { std::env::set_var(env_name, "sk-test") };
    let args = serde_json::json!({
        "questions": [{
            "question": "Which database?",
            "header": "Storage",
            "options": [
                {"label": "Postgres", "description": "Relational storage"},
                {"label": "SQLite", "description": "Embedded storage"}
            ],
            "multi_select": false
        }]
    });
    let step1 = sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_q","function":{"name":"AskUserQuestion","arguments":args.to_string()}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ]);
    let step2 = sse(&[
        serde_json::json!({"choices":[{"delta":{"content":"Using Postgres."},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":3}}),
    ]);
    let base = serve(vec![step1, step2]);
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"
[permissions]
mode = "yolo"
[providers.local]
base_url = "{base}/v1"
auth = "bearer"
api_key_env = "{env_name}"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
    let mut app = App::new(AppState::load(home, work));
    app.handle_key(&key_enter()); // trust gate
    type_line(&mut app, "ask me");
    app.handle_key(&key_enter());
    let asked = wait_until(&mut app, Duration::from_secs(5), |a| {
        a.pending_question.is_some()
    });
    assert!(
        asked,
        "question dialog never appeared: {:?}",
        app.transcript
    );
    let s = screen(&app);
    assert!(s.contains("Which database?"), "{s}");
    assert!(s.contains("→ [1] Postgres"), "{s}");
    assert!(s.contains("Waiting for your input"), "{s}");
    // Enter picks option 1; a single question submits immediately.
    app.handle_key(&key_enter());
    assert!(app.pending_question.is_none());
    let done = wait_until(&mut app, Duration::from_secs(5), |a| !a.is_turn_active());
    assert!(done, "turn did not finish: {:?}", app.transcript);
    let s = screen(&app);
    assert!(s.contains("Collected your answers"), "{s}");
    assert!(s.contains("Q  Which database?"), "{s}");
    assert!(s.contains("→  Postgres"), "{s}");
    assert!(s.contains("Using Postgres."), "{s}");
    assert!(!s.contains("→ AskUserQuestion"), "{s}");
}
