//! CLI `omnicode web` process against a real daemon + mock provider + SPA
//! (spec 0056 R11–R12).

mod common;

use std::net::{SocketAddr, TcpListener};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use common::http;
use common::{MockProvider, text_step, write_local_config};
use serde_json::json;

struct ChildGuard(Option<Child>);

impl ChildGuard {
    fn child(&mut self) -> &mut Child {
        self.0.as_mut().expect("child present")
    }

    fn take(&mut self) -> Child {
        self.0.take().expect("child present")
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().expect("local addr").port()
}

fn write_assets(dir: &Path) {
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    std::fs::write(
        dir.join("index.html"),
        "<!doctype html><html><body><div id=\"app\">CHK-LIVE-SPA</div><script type=\"module\" src=\"/assets/app.js\"></script></body></html>",
    )
    .unwrap();
    std::fs::write(dir.join("assets/app.js"), "console.log('live');").unwrap();
}

fn wait_ready(addr: SocketAddr, guard: &mut ChildGuard) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(status) = guard.child().try_wait().expect("try_wait") {
            panic!("daemon exited before becoming ready: {status}");
        }
        if let Ok(response) = http::get(addr, "/healthz")
            && response.status == 200
        {
            return;
        }
        assert!(Instant::now() < deadline, "daemon did not become ready");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn read_token(home: &Path) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        if let Ok(token) = std::fs::read_to_string(home.join("daemon.token")) {
            let token = token.trim().to_string();
            if !token.is_empty() {
                return token;
            }
        }
        assert!(Instant::now() < deadline, "daemon token file not written");
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn web_process_serves_spa_exchanges_cookie_runs_a_turn_and_shuts_down() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    let assets = dir.path().join("dist");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_assets(&assets);

    let provider = MockProvider::start(vec![text_step("CHK_CLI_DAEMON")]);
    write_local_config(&home, &provider.url, "yolo");
    let port = free_port();
    let mut command = Command::new(env!("CARGO_BIN_EXE_omnicode"));
    command
        .arg("--home")
        .arg(&home)
        .arg("--cwd")
        .arg(&work)
        .args(["web", "--no-open", "--host", "127.0.0.1", "--port"])
        .arg(port.to_string())
        .env("OMNICODE_WEB_DIR", &assets)
        .env_remove("OMNICODE_HOME")
        .env_remove("OMNICODE_MANAGED_CONFIG")
        .env_remove("OMNICODE_MODEL_OUTPUT_FORMAT")
        .env_remove("OMNICODE_EXPERIMENTAL_MEMORY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut guard = ChildGuard(Some(command.spawn().expect("spawn omnicode web")));
    let addr: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
    wait_ready(addr, &mut guard);
    let token = read_token(&home);

    // Hosted SPA + security/cache headers.
    let index = http::get(addr, "/").expect("GET /");
    assert_eq!(index.status, 200, "{}", index.text());
    let html = index.text();
    assert!(html.contains("CHK-LIVE-SPA"), "{html}");
    let csp = index.header("content-security-policy").unwrap_or("");
    assert!(csp.contains("script-src 'self'"), "{csp}");
    assert!(csp.contains("frame-ancestors 'none'"), "{csp}");
    assert_eq!(index.header("x-content-type-options"), Some("nosniff"));
    assert_eq!(index.header("cache-control"), Some("no-store"));
    let asset = http::get(addr, "/assets/app.js").expect("GET asset");
    assert_eq!(asset.status, 200);
    assert_eq!(asset.text(), "console.log('live');");
    assert!(
        asset
            .header("content-type")
            .unwrap_or("")
            .starts_with("text/javascript")
    );
    assert_eq!(
        asset.header("cache-control"),
        Some("public, max-age=31536000, immutable")
    );

    // Meta reports the SPA capability.
    let meta = http::request(
        addr,
        "GET",
        "/api/v1/meta",
        &http::with_bearer(&token),
        None,
    )
    .expect("GET meta");
    assert_eq!(meta.status, 200, "{}", meta.text());
    let meta = meta.json();
    assert_eq!(meta["data"]["capabilities"]["web_ui"], true, "{meta}");

    // Cookie exchange, then cookie-only session/prompt flow.
    let exchange = http::post_json(
        addr,
        "/api/v1/auth/exchange",
        &[],
        &json!({ "token": token, "grant": "interactive" }),
    )
    .expect("exchange");
    assert_eq!(exchange.status, 200, "{}", exchange.text());
    let set_cookie = exchange.header("set-cookie").expect("set-cookie");
    assert!(set_cookie.contains("HttpOnly"), "{set_cookie}");
    let pair = set_cookie.split(';').next().expect("cookie pair");
    let cookie = pair
        .strip_prefix("omnicode_session=")
        .expect("session cookie prefix");
    let auth_headers = http::with_cookie(cookie);
    let session = http::request(addr, "GET", "/api/v1/auth/session", &auth_headers, None)
        .expect("auth session");
    assert_eq!(session.status, 200, "{}", session.text());
    let session = session.json();
    assert_eq!(session["data"]["credential"], "session", "{session}");
    assert_eq!(session["data"]["grant"], "interactive");

    let created = http::post_json(
        addr,
        "/api/v1/sessions",
        &auth_headers,
        &json!({ "title": "CLI live", "work_dir": work.display().to_string() }),
    )
    .expect("create session");
    assert_eq!(created.status, 201, "{}", created.text());
    let id = created.json()["data"]["session"]["id"]
        .as_str()
        .expect("session id")
        .to_string();

    let prompt = http::post_json(
        addr,
        &format!("/api/v1/sessions/{id}/prompt"),
        &auth_headers,
        &json!({ "text": "hello daemon", "wait": true }),
    )
    .expect("prompt");
    assert_eq!(prompt.status, 200, "{}", prompt.text());
    let prompt = prompt.json();
    assert!(
        prompt["data"]["turn"]["events"]
            .as_array()
            .is_some_and(|events| events.iter().any(|event| {
                event["kind"] == "assistant_message" && event["payload"]["text"] == "CHK_CLI_DAEMON"
            })),
        "{prompt}"
    );
    let requests = provider.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].to_string().contains("hello daemon"));

    let messages = http::request(
        addr,
        "GET",
        &format!("/api/v1/sessions/{id}/messages"),
        &auth_headers,
        None,
    )
    .expect("messages");
    assert_eq!(messages.status, 200, "{}", messages.text());
    let messages = messages.json();
    assert!(
        messages["data"]["entries"]
            .as_array()
            .is_some_and(|entries| entries.iter().any(|entry| {
                entry["role"] == "assistant" && entry["text"] == "CHK_CLI_DAEMON"
            })),
        "{messages}"
    );

    // Admin graceful shutdown makes the CLI process exit successfully.
    let shutdown = http::request(
        addr,
        "POST",
        "/api/v1/shutdown",
        &http::with_bearer(&token),
        None,
    )
    .expect("shutdown");
    assert_eq!(shutdown.status, 202, "{}", shutdown.text());
    let mut child = guard.take();
    let deadline = Instant::now() + Duration::from_secs(10);
    let status = loop {
        if let Some(status) = child.try_wait().expect("try_wait") {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("omnicode web did not exit after shutdown");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(status.success(), "omnicode web exited with {status}");
}
