//! TUI `/mcp` actions (spec 0030c): real connect/ping test, OAuth auth state
//! and OAuth login trigger against a local mock server.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use omnicode_sdk::mcp::oauth::{OAuthEntry, OAuthStore, TokenBundle, canonical_server_key};
use omnicode_sdk::mcp::oauth_token::now_secs;
use omnicode_tui::App;
use omnicode_tui::keys::{KeyCode, KeyEvent, key_char, key_enter};
use omnicode_tui::state::AppState;

mod mcp_support;
use mcp_support::{MockServer, start_mock};

struct EnvGuard;

impl EnvGuard {
    fn no_browser() -> Self {
        // SAFETY: only this test file mutates this variable, and only the
        // OAuth-trigger test reads it.
        unsafe { std::env::set_var("OMNICODE_NO_BROWSER", "1") };
        Self
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        // SAFETY: see EnvGuard::no_browser.
        unsafe { std::env::remove_var("OMNICODE_NO_BROWSER") };
    }
}

fn app(home: &std::path::Path, work: &std::path::Path) -> App {
    let state = AppState::load(home.to_path_buf(), work.to_path_buf());
    let mut app = App::new(state);
    app.handle_key(&key_enter()); // trust gate
    app
}

fn type_line(app: &mut App, text: &str) {
    for ch in text.chars() {
        app.handle_key(&key_char(ch));
    }
}

fn screen(app: &App) -> String {
    app.render_lines(300, 40)
        .iter()
        .map(|line| {
            line.spans
                .iter()
                .map(|span| span.content.as_ref())
                .collect::<String>()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn write_server(home: &std::path::Path, server: serde_json::Value) {
    std::fs::write(
        home.join("mcp.json"),
        serde_json::json!({"mcpServers": {"demo": server}}).to_string(),
    )
    .unwrap();
}

fn send_callback(redirect_uri: &str, code: &str, state: &str) -> String {
    let url = omnicode_egress::Url::parse(redirect_uri).unwrap();
    let addr = format!("{}:{}", url.host_str().unwrap(), url.port().unwrap());
    let mut stream = TcpStream::connect(addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let request = format!(
        "GET /callback?code={code}&state={state} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
        url.host_str().unwrap()
    );
    stream.write_all(request.as_bytes()).unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

#[test]
fn mcp_manager_tests_connection_pings_and_shows_auth_state() {
    let mock: MockServer = start_mock();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_server(
        &home,
        serde_json::json!({
            "transport": "http",
            "url": mock.mcp_url,
            "auth": "oauth",
            "allow_private_network": true
        }),
    );
    let mut store = OAuthStore::default();
    store
        .set(
            &mock.mcp_url,
            OAuthEntry {
                server_url: canonical_server_key(&mock.mcp_url).unwrap(),
                token_endpoint: format!("{}/token", mock.base),
                client_id: "client-1".into(),
                token: Some(TokenBundle {
                    access_token: "access-1".into(),
                    refresh_token: Some("refresh-1".into()),
                    expires_at: Some(now_secs() + 3_600),
                    scope: Some("mcp".into()),
                    token_type: Some("Bearer".into()),
                }),
                updated_at: now_secs(),
                ..Default::default()
            },
        )
        .unwrap();
    store.write(&home.join("oauth").join("mcp.json")).unwrap();

    let mut app = app(&home, &work);
    type_line(&mut app, "/mcp");
    app.handle_key(&key_enter());
    let text = screen(&app);
    assert!(text.contains("oauth: token valid"), "{text}");

    // The single server row is selected initially; open actions.
    app.handle_key(&key_enter());
    let actions = screen(&app);
    assert!(actions.contains("Test connection"), "{actions}");
    assert!(actions.contains("OAuth login"), "{actions}");
    app.handle_key(&key_enter());
    let text = screen(&app);
    assert!(
        text.contains("Connected to \"demo\": 1 tool(s), ping ok (OAuth: token valid)."),
        "{text}"
    );
    let requests = mock.requests.lock().unwrap().clone();
    let mcp = requests
        .iter()
        .find(|request| request.path == "/mcp")
        .expect("MCP initialize request");
    assert_eq!(
        mcp.headers.get("authorization").map(String::as_str),
        Some("Bearer access-1")
    );
    assert!(
        !requests.iter().any(|request| request.path == "/token"),
        "valid token must not refresh"
    );
}

#[test]
fn mcp_manager_oauth_action_prints_url_and_stores_token() {
    let _env = EnvGuard::no_browser();
    let mock = start_mock();
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_server(
        &home,
        serde_json::json!({
            "transport": "http",
            "url": mock.mcp_url,
            "auth": "oauth",
            "allow_private_network": true
        }),
    );
    let mut app = app(&home, &work);
    type_line(&mut app, "/mcp");
    app.handle_key(&key_enter());
    let text = screen(&app);
    assert!(text.contains("oauth: login required"), "{text}");

    // The single server row is selected initially; open actions, then pick
    // OAuth login (second option after Test connection).
    app.handle_key(&key_enter());
    app.handle_key(&KeyEvent::new(KeyCode::Down));
    app.handle_key(&key_enter());
    let text = screen(&app);
    let line = text
        .lines()
        .find(|line| line.contains("OAuth login for \"demo\""))
        .unwrap_or_else(|| panic!("OAuth login status line in:\n{text}"));
    let url = line
        .split_once("open ")
        .map(|(_, rest)| rest.trim())
        .expect("authorization URL in status");
    let parsed = omnicode_egress::Url::parse(url).unwrap();
    assert_eq!(parsed.path(), "/authorize");
    let query: std::collections::BTreeMap<String, String> = parsed
        .query_pairs()
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect();
    *mock.expected_challenge.lock().unwrap() = Some(query["code_challenge"].clone());
    let response = send_callback(&query["redirect_uri"], "code-123", &query["state"]);
    assert!(response.starts_with("HTTP/1.1 200 OK"), "{response}");

    let store_path = home.join("oauth").join("mcp.json");
    let mut token = None;
    for _ in 0..100 {
        if let Ok(store) = OAuthStore::read(&store_path)
            && let Some(entry) = store.get(&mock.mcp_url)
            && let Some(found) = entry.token.as_ref()
        {
            token = Some(found.clone());
            break;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let token = token.expect("OAuth token stored after callback");
    assert_eq!(token.access_token, "access-1");
    assert_eq!(token.refresh_token.as_deref(), Some("refresh-1"));
}
