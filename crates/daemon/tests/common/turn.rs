//! Shared helpers for live provider/tool integration tests (spec 0056).

#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::provider::MockProvider;
use super::ws::WsClient;
use super::{HttpRequest, TestDaemon, assert_ok, post_client_json, send};
use serde_json::{Value, json};

pub const WAIT: Duration = Duration::from_secs(10);

pub fn write_config(home: &Path, provider_url: &str, mode: &str, restore: bool) {
    let experimental = if restore {
        "\n[experimental]\nfile_restore = true\n"
    } else {
        ""
    };
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "{mode}"
{experimental}
[providers.local]
base_url = "{provider_url}/v1"
auth = "none"
wire = "openai-chat"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::create_dir_all(home).unwrap();
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

pub async fn start_daemon_with_provider(
    provider: &MockProvider,
    mode: &str,
    restore: bool,
) -> (TestDaemon, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let home = root.path().join("home");
    let work = root.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    write_config(&home, provider.url(), mode, restore);
    let daemon = omnicode_daemon::start(omnicode_daemon::DaemonOptions::new(&home))
        .await
        .expect("daemon start");
    (TestDaemon { daemon, root }, work)
}

pub async fn create_session(td: &TestDaemon, work: &Path, title: &str) -> String {
    let response = post_client_json(
        td,
        "/api/v1/sessions",
        td.token(),
        "web",
        &json!({ "title": title, "work_dir": work.display().to_string() }),
    )
    .await;
    assert_ok(&response, 201)["session"]["id"]
        .as_str()
        .expect("session id")
        .to_string()
}

pub async fn connect_ws(td: &TestDaemon, id: &str) -> WsClient {
    let ticket = WsClient::ticket(td, td.token(), Some("web")).await;
    let mut ws = WsClient::connect_ticket(td, &ticket)
        .await
        .expect("ws upgrade");
    ws.ready().await;
    ws.subscribe(id, 0).await;
    ws
}

pub fn event_kinds(events: &Value) -> Vec<String> {
    events
        .as_array()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row["kind"].as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

pub fn entries(data: &Value) -> &[Value] {
    data["entries"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_else(|| panic!("missing entries: {data}"))
}

pub async fn prompt_with_approval(
    td: &TestDaemon,
    ws: &mut WsClient,
    id: &str,
    text: &str,
    decision: &str,
) -> (super::HttpResponse, Value) {
    let path = format!("/api/v1/sessions/{id}/prompt");
    let body = json!({ "text": text, "wait": true });
    let prompt = post_client_json(td, &path, td.token(), "web", &body);
    let drive = async {
        let frame = ws
            .recv_type("approval_request", WAIT)
            .await
            .expect("approval_request frame");
        assert_eq!(frame["request"]["tool_name"], "Write");
        let approval_id = frame["request"]["id"].as_str().expect("approval id");
        let response = send(
            td,
            HttpRequest::new("POST", &format!("/api/v1/approvals/{approval_id}"))
                .bearer(td.token())
                .header("content-type", "application/json")
                .raw_body(serde_json::to_vec(&json!({ "decision": decision })).unwrap()),
        )
        .await;
        assert_ok(&response, 200);
        frame
    };
    let (response, frame) = tokio::join!(prompt, drive);
    (response, frame)
}
