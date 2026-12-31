//! Plugin, GUI-state, connections and debug routes (spec 0025e R50–R53).

mod common;

use common::{
    HttpRequest, TestDaemon, assert_error, assert_ok, client_request, create_session, exchange,
    post_client_json, send, start_daemon, start_with,
};
use serde_json::json;

fn get_path(td: &TestDaemon, path: &str) -> HttpRequest {
    client_request("GET", path, td.token(), "web")
}

/// A minimal valid plugin directory (manifest with one skill).
fn plugin_dir(root: &std::path::Path, name: &str) -> std::path::PathBuf {
    let dir = root.join(name);
    std::fs::create_dir_all(dir.join("skills").join("hello")).expect("plugin dir");
    std::fs::write(
        dir.join("skills").join("hello").join("SKILL.md"),
        "---\nname: hello\ndescription: Hello skill\n---\nSay hi.\n",
    )
    .expect("skill");
    std::fs::write(
        dir.join("omnicode.plugin.json"),
        serde_json::json!({
            "name": name,
            "version": "1.0.0",
            "description": "Test plugin",
            "skills": "./skills",
        })
        .to_string(),
    )
    .expect("manifest");
    dir
}

#[tokio::test]
async fn plugins_list_install_enable_disable_and_remove() {
    let td = start_daemon().await;
    let empty = assert_ok(&send(&td, get_path(&td, "/api/v1/plugins")).await, 200);
    assert_eq!(empty["plugins"], json!([]));
    assert!(empty["diagnostics"].is_array());
    assert!(empty["engine_host_version"].is_string());

    let root = tempfile::tempdir().expect("plugin root");
    let dir = plugin_dir(root.path(), "demo-plugin");

    let installed = assert_ok(
        &post_client_json(
            &td,
            "/api/v1/plugins",
            td.token(),
            "web",
            &json!({ "source_dir": dir.display().to_string() }),
        )
        .await,
        200,
    );
    let plugins = installed["plugins"].as_array().expect("plugins");
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0]["id"], "demo-plugin");
    assert_eq!(plugins[0]["enabled"], true);

    let disabled = assert_ok(
        &send(
            &td,
            client_request("PATCH", "/api/v1/plugins/demo-plugin", td.token(), "web")
                .header("content-type", "application/json")
                .raw_body(b"{\"enabled\":false}".to_vec()),
        )
        .await,
        200,
    );
    assert_eq!(disabled["plugins"][0]["enabled"], false);
    let unknown = send(
        &td,
        client_request("PATCH", "/api/v1/plugins/nope", td.token(), "web")
            .header("content-type", "application/json")
            .raw_body(b"{\"enabled\":true}".to_vec()),
    )
    .await;
    assert_error(&unknown, 404, "not_found");

    let bad_source = post_client_json(
        &td,
        "/api/v1/plugins",
        td.token(),
        "web",
        &json!({ "source_dir": "/definitely/not/here" }),
    )
    .await;
    assert_error(&bad_source, 400, "invalid_request");

    let removed = assert_ok(
        &send(
            &td,
            HttpRequest::new("DELETE", "/api/v1/plugins/demo-plugin")
                .bearer(td.token())
                .header("x-omnicode-client-id", "web"),
        )
        .await,
        200,
    );
    assert_eq!(removed["plugins"], json!([]));
    let gone = send(
        &td,
        HttpRequest::new("DELETE", "/api/v1/plugins/demo-plugin")
            .bearer(td.token())
            .header("x-omnicode-client-id", "web"),
    )
    .await;
    assert_error(&gone, 404, "not_found");

    // Read sessions can list plugins; install needs admin.
    let (exchange_response, cookie) = exchange(&td, td.token(), Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/plugins").cookie(&cookie),
        )
        .await,
        200,
    );
    let denied = send(
        &td,
        HttpRequest::new("POST", "/api/v1/plugins")
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{\"source_dir\":\"/tmp\"}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
}

#[tokio::test]
async fn gui_state_round_trips_per_key_and_whole_object() {
    let td = start_daemon().await;
    let empty = assert_ok(&send(&td, get_path(&td, "/api/v1/gui/state")).await, 200);
    assert_eq!(empty["values"], json!({}));

    let set = assert_ok(
        &send(
            &td,
            client_request("PUT", "/api/v1/gui/state/layout.sidebar", td.token(), "web")
                .header("content-type", "application/json")
                .raw_body(b"{\"value\":{\"width\":280}}".to_vec()),
        )
        .await,
        200,
    );
    assert_eq!(set["value"]["width"], 280);
    let got = assert_ok(
        &send(&td, get_path(&td, "/api/v1/gui/state/layout.sidebar")).await,
        200,
    );
    assert_eq!(got["value"]["width"], 280);
    assert_error(
        &send(&td, get_path(&td, "/api/v1/gui/state/nope")).await,
        404,
        "not_found",
    );
    assert_error(
        &send(
            &td,
            client_request("PUT", "/api/v1/gui/state/bad%20key", td.token(), "web")
                .header("content-type", "application/json")
                .raw_body(b"{\"value\":1}".to_vec()),
        )
        .await,
        400,
        "invalid_request",
    );

    let replaced = assert_ok(
        &send(
            &td,
            client_request("PUT", "/api/v1/gui/state", td.token(), "web")
                .header("content-type", "application/json")
                .raw_body(b"{\"values\":{\"a\":1,\"b\":2}}".to_vec()),
        )
        .await,
        200,
    );
    assert_eq!(replaced["values"], json!({"a": 1, "b": 2}));
    let cleared = assert_ok(
        &send(
            &td,
            client_request("PUT", "/api/v1/gui/state/a", td.token(), "web")
                .header("content-type", "application/json")
                .raw_body(b"{\"value\":null}".to_vec()),
        )
        .await,
        200,
    );
    assert!(cleared["value"].is_null());
    let deleted = assert_ok(
        &send(
            &td,
            HttpRequest::new("DELETE", "/api/v1/gui/state/b")
                .bearer(td.token())
                .header("x-omnicode-client-id", "web"),
        )
        .await,
        200,
    );
    assert_eq!(deleted["deleted"], "b");
    let whole = assert_ok(&send(&td, get_path(&td, "/api/v1/gui/state")).await, 200);
    assert_eq!(whole["values"], json!({}));
    // The store file is private.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(td.home_dir().join("gui/state.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let (exchange_response, cookie) = exchange(&td, td.token(), Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/gui/state").cookie(&cookie),
        )
        .await,
        200,
    );
    let denied = send(
        &td,
        HttpRequest::new("PUT", "/api/v1/gui/state/a")
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{\"value\":1}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
}

#[tokio::test]
async fn connections_report_providers_mcp_and_account() {
    let td = start_daemon().await;
    let status = assert_ok(&send(&td, get_path(&td, "/api/v1/connections")).await, 200);
    assert!(status["providers"].is_array());
    assert!(status["mcp"].is_array());
    // Add a provider with a key and an MCP server; both show up.
    assert_ok(
        &post_client_json(
            &td,
            "/api/v1/providers",
            td.token(),
            "web",
            &json!({ "id": "acme", "base_url": "https://api.acme.test/v1", "api_key": "sk-x" }),
        )
        .await,
        200,
    );
    assert_ok(
        &post_client_json(
            &td,
            "/api/v2/mcp",
            td.token(),
            "web",
            &json!({ "name": "fs", "config": { "command": "/bin/false" } }),
        )
        .await,
        200,
    );
    let status = assert_ok(&send(&td, get_path(&td, "/api/v1/connections")).await, 200);
    let acme = status["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|provider| provider["id"] == "acme")
        .expect("acme connection");
    assert_eq!(acme["has_key"], true);
    assert_eq!(acme["configured"], true);
    assert_eq!(status["mcp"][0]["name"], "fs");
    assert_eq!(status["mcp"][0]["enabled"], true);
}

#[tokio::test]
async fn debug_routes_are_gated_off_by_default_and_admin_only_when_enabled() {
    let td = start_daemon().await;
    let id = create_session(&td, td.token(), "Debug").await;
    // Off by default.
    for path in [
        "/api/v1/debug/subsystems",
        "/api/v1/debug/paths",
        "/api/v1/debug/interactions",
        &format!("/api/v1/debug/sessions/{id}/events"),
        &format!("/api/v1/debug/sessions/{id}/transcript"),
    ] {
        assert_error(&send(&td, get_path(&td, path)).await, 403, "debug_disabled");
    }
    let model = send(
        &td,
        get_path(
            &td,
            "/api/v1/debug/models?provider=anthropic&model=claude-sonnet-4-5",
        ),
    )
    .await;
    assert_error(&model, 403, "debug_disabled");

    // Enabled through config: admin can read, a read-grant session cannot.
    assert_ok(
        &send(
            &td,
            client_request("PUT", "/api/v1/config", td.token(), "web")
                .header("content-type", "application/json")
                .raw_body(b"{\"set\":{\"daemon\":{\"debug\":true}}}".to_vec()),
        )
        .await,
        200,
    );
    let subsystems = assert_ok(
        &send(&td, get_path(&td, "/api/v1/debug/subsystems")).await,
        200,
    );
    assert!(subsystems["home"].is_string());
    assert!(subsystems["sessions"]["total"].is_u64());
    let paths = assert_ok(&send(&td, get_path(&td, "/api/v1/debug/paths")).await, 200);
    assert!(paths["config"].as_str().unwrap().ends_with("config.toml"));
    let interactions = assert_ok(
        &send(&td, get_path(&td, "/api/v1/debug/interactions")).await,
        200,
    );
    assert!(interactions["approvals"].is_array());
    assert!(interactions["connections"].is_u64());
    let events = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/debug/sessions/{id}/events?limit=10")),
        )
        .await,
        200,
    );
    assert!(
        events["events"]
            .as_array()
            .is_some_and(|events| !events.is_empty())
    );
    let transcript = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/debug/sessions/{id}/transcript")),
        )
        .await,
        200,
    );
    assert!(transcript["entries"].is_array());
    let model = assert_ok(
        &send(
            &td,
            get_path(
                &td,
                "/api/v1/debug/models?provider=anthropic&model=claude-sonnet-4-5",
            ),
        )
        .await,
        200,
    );
    assert!(model["context_window"].is_u64() || model["context_window"].is_null());

    let (exchange_response, cookie) = exchange(&td, td.token(), Some("read")).await;
    assert_ok(&exchange_response, 200);
    let denied = send(
        &td,
        HttpRequest::new("GET", "/api/v1/debug/subsystems").cookie(&cookie),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");

    // The environment flag enables debug routes too. `cargo test` runs the
    // tests of one binary in threads of one process, so this check runs last
    // inside this test: a separate test would race on the process
    // environment with the gate checks above.
    // SAFETY: no other test in this binary reads OMNICODE_DAEMON_DEBUG; the
    // variable is set once here and never removed.
    unsafe {
        std::env::set_var("OMNICODE_DAEMON_DEBUG", "1");
    }
    let env_td = start_with(|_| {}).await;
    let subsystems = send(&env_td, get_path(&env_td, "/api/v1/debug/subsystems")).await;
    assert_ok(&subsystems, 200);
}
