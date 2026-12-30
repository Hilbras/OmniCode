//! Broker-proxied Bash environment test (spec 0031c): child env has proxy
//! variables and no credential-like values. Single test so process env
//! mutation cannot race with sibling tests.

use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use omnicode_egress::BrokerCredential;
use omnicode_tools::{CallRequest, ToolContext, builtins::registry, scheduler::Scheduler};
use serde_json::json;

struct EnvGuard {
    saved: Vec<(String, Option<String>)>,
}

impl EnvGuard {
    fn set(values: &[(&str, &str)]) -> Self {
        let mut saved = Vec::new();
        for (key, value) in values {
            saved.push((key.to_string(), std::env::var(key).ok()));
            // SAFETY: single test in this binary.
            unsafe { std::env::set_var(key, value) };
        }
        Self { saved }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        // SAFETY: single test in this binary.
        unsafe {
            for (key, value) in &self.saved {
                match value {
                    Some(value) => std::env::set_var(key, value),
                    None => std::env::remove_var(key),
                }
            }
        }
    }
}

#[tokio::test]
async fn proxied_child_env_has_proxy_vars_but_no_secret_keys() {
    let _guard = EnvGuard::set(&[
        ("OPENAI_API_KEY", "sk-test-supersecret"),
        ("OMNICODE_TEST_TOKEN", "token-supersecret"),
        ("ANTHROPIC_AUTH_TOKEN", "auth-supersecret"),
    ]);
    let dir = tempfile::tempdir().unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let mut ctx = ToolContext::new(dir.path());
    ctx.allowed_hosts = Some(vec!["api.example.com".to_string()]);
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": "env"}),
            },
            &ctx,
        )
        .await;
    assert!(!res.is_error, "{}", res.content);
    assert!(res.content.contains("PATH="), "{}", res.content);
    assert!(
        res.content.contains("HTTPS_PROXY=http://omnicode:"),
        "{}",
        res.content
    );
    assert!(
        res.content.contains("HTTP_PROXY=http://omnicode:"),
        "{}",
        res.content
    );
    assert!(
        res.content.contains("http_proxy=http://omnicode:"),
        "{}",
        res.content
    );
    assert!(
        res.content.contains("ALL_PROXY=http://omnicode:"),
        "{}",
        res.content
    );
    for secret in ["supersecret", "sk-test", "token-super", "auth-super"] {
        assert!(
            !res.content.contains(secret),
            "secret leaked into child env: {}\n{}",
            secret,
            res.content
        );
    }
    for name in [
        "OPENAI_API_KEY",
        "OMNICODE_TEST_TOKEN",
        "ANTHROPIC_AUTH_TOKEN",
    ] {
        assert!(
            !res.content.contains(name),
            "{name} in env:\n{}",
            res.content
        );
    }
    // Per-run proxy token appears only in the proxy URL, not as a separate var.
    let line = res
        .content
        .lines()
        .find(|line| line.starts_with("HTTPS_PROXY="))
        .unwrap();
    let url = line.trim_start_matches("HTTPS_PROXY=");
    assert!(url.contains('@'), "{url}");
}

fn spawn_upstream() -> (u16, Arc<Mutex<String>>, Arc<AtomicBool>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(String::new()));
    let seen_clone = seen.clone();
    let stop = Arc::new(AtomicBool::new(false));
    let stop_clone = stop.clone();
    std::thread::spawn(move || {
        while !stop_clone.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    use std::io::{Read, Write};
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut buf = Vec::new();
                    let mut chunk = [0u8; 2048];
                    while let Ok(n) = stream.read(&mut chunk) {
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&chunk[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    *seen_clone.lock().unwrap() = String::from_utf8_lossy(&buf).to_string();
                    let body = "BROKER_UPSTREAM_OK";
                    let response = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = stream.write_all(response.as_bytes());
                    let _ = stream.flush();
                }
                Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(2));
                }
                Err(_) => break,
            }
        }
    });
    (port, seen, stop)
}

#[tokio::test]
async fn proxied_bash_request_is_allowed_injected_and_denied() {
    if std::process::Command::new("curl")
        .arg("--version")
        .output()
        .is_err()
    {
        eprintln!("skipping Bash broker curl test: curl unavailable");
        return;
    }
    let (port, seen, stop) = spawn_upstream();
    let dir = tempfile::tempdir().unwrap();
    let r = registry();
    let sched = Scheduler::new();
    let mut ctx = ToolContext::new(dir.path());
    ctx.allowed_hosts = Some(vec!["127.0.0.1".to_string()]);
    ctx.egress_credentials.push(BrokerCredential::new(
        "127.0.0.1",
        "authorization",
        "Bearer INJECTED-SECRET",
    ));
    let res = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "1".into(),
                name: "Bash".into(),
                args: json!({"command": format!("curl -fsS http://127.0.0.1:{port}/via-bash")}),
            },
            &ctx,
        )
        .await;
    assert!(!res.is_error, "{}", res.content);
    assert!(
        res.content.contains("BROKER_UPSTREAM_OK"),
        "{}",
        res.content
    );
    assert!(!res.content.contains("INJECTED-SECRET"), "{}", res.content);
    let request = seen.lock().unwrap().clone();
    let lower = request.to_lowercase();
    assert!(
        lower.contains("authorization: bearer injected-secret"),
        "{request}"
    );
    assert!(lower.contains("get /via-bash http/1.1"), "{request}");
    stop.store(true, Ordering::SeqCst);

    // A host outside the exec-policy allowlist is refused by the broker.
    let denied = sched
        .run_one(
            &r,
            &CallRequest {
                call_id: "2".into(),
                name: "Bash".into(),
                args: json!({"command": "curl -sS http://127.0.0.2:9/nope"}),
            },
            &ctx,
        )
        .await;
    assert!(
        denied.content.contains("Command not run") || denied.content.contains("not allowed"),
        "{}",
        denied.content
    );
}
