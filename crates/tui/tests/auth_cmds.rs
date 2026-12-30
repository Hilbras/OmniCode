//! `/login` and `/logout` TUI commands against a local mock OAuth server.

use std::io::{Read, Write};
use std::net::TcpListener;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use omnicode_auth::TokenStorage;
use omnicode_tui::App;
use omnicode_tui::keys::{key_char, key_enter};
use omnicode_tui::state::AppState;

struct Mock {
    base: String,
    stop: Arc<AtomicBool>,
}

impl Drop for Mock {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = std::net::TcpStream::connect(self.base.trim_start_matches("http://"));
    }
}

fn serve_oauth() -> Mock {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_thread = stop.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            if stop_thread.load(Ordering::SeqCst) {
                break;
            }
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
            let head_end = head_end.unwrap_or(0);
            let request = String::from_utf8_lossy(&buf[..head_end]).to_string();
            let path = request
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/");
            let body = match path {
                "/api/oauth/device_authorization" => {
                    r#"{"user_code":"TUI-1","device_code":"dev-tui","verification_uri":"https://verify.test/device","verification_uri_complete":"https://verify.test/device?code=TUI-1","expires_in":600,"interval":1}"#.to_string()
                }
                "/api/oauth/token" => {
                    r#"{"access_token":"tok-tui","refresh_token":"tok-tui-r","expires_in":3600,"token_type":"Bearer","scope":"openid"}"#.to_string()
                }
                _ => "{}".to_string(),
            };
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
        }
    });
    Mock {
        base: format!("http://{addr}"),
        stop,
    }
}

fn type_line(app: &mut App, text: &str) {
    for c in text.chars() {
        app.handle_key(&key_char(c));
    }
}

fn screen(app: &App) -> String {
    app.render_lines(110, 44)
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

#[test]
fn tui_login_and_logout_manage_managed_credentials() {
    let mock = serve_oauth();
    unsafe {
        std::env::set_var("OMNICODE_OAUTH_HOST", &mock.base);
        std::env::set_var("OMNICODE_BASE_URL", format!("{}/v1", mock.base));
    }
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let state = AppState::load(home.clone(), work);
    let mut app = App::new(state);
    app.handle_key(&key_enter());
    assert!(app.state.trusted);

    type_line(&mut app, "/login");
    app.handle_key(&key_enter());
    let text = screen(&app);
    assert!(
        text.contains("Logged in to managed:omnicode."),
        "login output: {text}"
    );
    assert!(TokenStorage::new(&home).load("omnicode").unwrap().is_some());

    type_line(&mut app, "/logout");
    app.handle_key(&key_enter());
    let text = screen(&app);
    assert!(
        text.contains("Logged out of managed:omnicode."),
        "logout output: {text}"
    );
    assert!(TokenStorage::new(&home).load("omnicode").unwrap().is_none());
}
