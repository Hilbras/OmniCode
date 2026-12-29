//! Shared mock provider + config helpers for auxiliary model tests.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use omnicode_sdk::{Harness, HarnessOptions};

pub enum MockResponse {
    Sse(String),
    Http(u16, String),
}

pub fn serve(responses: Vec<MockResponse>) -> (String, Arc<Mutex<Vec<String>>>) {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = Arc::new(Mutex::new(responses));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let reqs = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let queue = queue.clone();
            let reqs = reqs.clone();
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
                            reqs.lock()
                                .unwrap()
                                .push(String::from_utf8_lossy(&buf[e..]).to_string());
                            break;
                        }
                    }
                }
                let response = {
                    let mut q = queue.lock().unwrap();
                    if q.is_empty() {
                        MockResponse::Sse(String::new())
                    } else {
                        q.remove(0)
                    }
                };
                let (status, headers, body) = match response {
                    MockResponse::Sse(body) => {
                        ("200 OK", "Content-Type: text/event-stream\r\n", body)
                    }
                    MockResponse::Http(code, body) => {
                        let status = match code {
                            400 => "400 Bad Request",
                            429 => "429 Too Many Requests",
                            _ => "500 Internal Server Error",
                        };
                        (status, "Content-Type: application/json\r\n", body)
                    }
                };
                let out = format!(
                    "HTTP/1.1 {status}\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(out.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    (format!("http://{addr}"), requests)
}

pub fn sse_text(text: &str) -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content":text}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":1200,"completion_tokens":300}})
    )
}

pub fn write_config(home: &std::path::Path, main_base: &str, aux_base: &str, extra: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/main-model"
effort = "medium"

[permissions]
mode = "yolo"

[providers.local]
base_url = "{main_base}/v1"
auth = "bearer"
api_key_env = "OMNICODE_SDK_W3_MAIN_KEY"
models = ["main-model"]
allow_private_network = true

[providers.aux]
base_url = "{aux_base}/v1"
auth = "bearer"
api_key_env = "OMNICODE_SDK_W3_AUX_KEY"
models = ["aux-small", "aux-title", "aux-compact"]
allow_private_network = true

{extra}
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

pub fn harness_in(
    dir: &tempfile::TempDir,
    main_base: &str,
    aux_base: &str,
    extra: &str,
) -> Harness {
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_config(&home, main_base, aux_base, extra);
    unsafe {
        std::env::set_var("OMNICODE_SDK_W3_MAIN_KEY", "sk-w3-main");
        std::env::set_var("OMNICODE_SDK_W3_AUX_KEY", "sk-w3-aux");
    }
    Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap()
}

pub fn read_config(home: &std::path::Path) -> omnicode_config::Config {
    omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap()
}
