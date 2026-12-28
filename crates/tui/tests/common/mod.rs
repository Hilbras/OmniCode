//! Shared live-turn TUI test harness (mock OpenAI SSE server + app setup).

use std::sync::Arc;
use std::time::{Duration, Instant};

use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter};
use omnicode_tui::state::AppState;

pub fn serve(responses: Vec<String>) -> String {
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

pub fn write_config(home: &std::path::Path, base_url: &str, mode: &str, env_name: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "{mode}"

[providers.local]
base_url = "{base_url}/v1"
auth = "bearer"
api_key_env = "{env_name}"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

pub fn app_with(dir: &std::path::Path, base_url: &str, mode: &str, env_name: &str) -> App {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_config(&home, base_url, mode, env_name);
    let state = AppState::load(home, work);
    let mut app = App::new(state);
    app.handle_key(&key_enter()); // trust gate
    assert!(app.state.trusted);
    app
}

pub fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

pub fn screen(app: &App) -> String {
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

/// Tick the app until `pred` holds or the timeout expires.
pub fn wait_until(app: &mut App, timeout: Duration, mut pred: impl FnMut(&App) -> bool) -> bool {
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

pub fn sse(chunks: &[serde_json::Value]) -> String {
    let mut body = String::new();
    for c in chunks {
        body.push_str(&format!("data: {c}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    body
}
