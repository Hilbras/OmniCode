//! CLI `login` / `logout` tests with a local mock OAuth server (spec 0029a).

use std::io::{Read, Write};
use std::net::TcpListener;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use omnicode_auth::{PROVIDER_ID, TokenStorage};

fn stored_api_key(home: &std::path::Path) -> Option<String> {
    let text = std::fs::read_to_string(home.join("credentials.json")).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    value
        .get(PROVIDER_ID)
        .and_then(|v| v.as_str())
        .map(str::to_string)
}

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
                    r#"{"user_code":"ABCD-1234","device_code":"dev-1","verification_uri":"https://verify.test/device","verification_uri_complete":"https://verify.test/device?code=ABCD-1234","expires_in":600,"interval":1}"#.to_string()
                }
                "/api/oauth/token" => {
                    r#"{"access_token":"tok-cli","refresh_token":"tok-cli-r","expires_in":3600,"token_type":"Bearer","scope":"openid"}"#.to_string()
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

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_omnicode"))
}

#[test]
fn cli_login_device_flow_stores_token_and_writes_provider_config() {
    let mock = serve_oauth();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let out = bin()
        .arg("--home")
        .arg(&home)
        .arg("login")
        .env("OMNICODE_OAUTH_HOST", &mock.base)
        .env("OMNICODE_BASE_URL", format!("{}/v1", mock.base))
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr: {stderr}");
    assert!(
        stderr.contains("Logged in to managed:omnicode"),
        "stderr: {stderr}"
    );
    assert!(stderr.contains("ABCD-1234"), "code printed: {stderr}");
    let token = TokenStorage::new(&home)
        .load("omnicode")
        .unwrap()
        .expect("stored token");
    assert_eq!(token.access_token, "tok-cli");
    let config = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .expect("config written");
    let entry = &config.providers[PROVIDER_ID];
    assert_eq!(entry.base_url, format!("{}/v1", mock.base));
    assert_eq!(entry.auth, "bearer");
    assert_eq!(config.model.provider, PROVIDER_ID);
}

#[test]
fn cli_login_api_key_and_logout_clear_credentials_and_config() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let out = bin()
        .arg("--home")
        .arg(&home)
        .arg("login")
        .arg("--api-key")
        .arg("sk-cli-key")
        .env_remove("OMNICODE_OAUTH_HOST")
        .env_remove("OMNICODE_AUTH_HOST")
        .env_remove("OMNICODE_BASE_URL")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr: {stderr}");
    assert!(
        stderr.contains("Logged in to managed:omnicode (API key)"),
        "stderr: {stderr}"
    );
    assert_eq!(stored_api_key(&home).as_deref(), Some("sk-cli-key"));
    let config = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();
    assert!(config.providers.contains_key(PROVIDER_ID));
    assert_eq!(config.model.provider, PROVIDER_ID);

    let out = bin()
        .arg("--home")
        .arg(&home)
        .arg("logout")
        .env_remove("OMNICODE_OAUTH_HOST")
        .env_remove("OMNICODE_AUTH_HOST")
        .env_remove("OMNICODE_BASE_URL")
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "stderr: {stderr}");
    assert!(
        stderr.contains("Logged out of managed:omnicode"),
        "stderr: {stderr}"
    );
    assert!(stored_api_key(&home).is_none());
    let config = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();
    assert!(!config.providers.contains_key(PROVIDER_ID));
    assert_eq!(config.model.provider, "anthropic");
}

#[test]
fn cli_login_rejects_invalid_region() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let out = bin()
        .arg("--home")
        .arg(&home)
        .arg("login")
        .arg("--region")
        .arg("mars")
        .output()
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("Invalid --region"), "stderr: {stderr}");
}
