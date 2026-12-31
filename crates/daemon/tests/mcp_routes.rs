//! MCP server routes (`/api/v2/mcp`, spec 0025d R40): CRUD over `mcp.json`,
//! the connectivity test and OAuth status.

mod common;

use common::{
    HttpRequest, HttpResponse, TestDaemon, assert_error, assert_ok, client_request, exchange,
    post_client_json, send, start_daemon,
};
use serde_json::{Value, json};

async fn request_json(
    td: &TestDaemon,
    method: &str,
    path: &str,
    token: &str,
    body: &Value,
) -> HttpResponse {
    send(
        td,
        client_request(method, path, token, "web")
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(body).expect("json encode")),
    )
    .await
}

#[tokio::test]
async fn mcp_servers_crud_test_and_auth_status() {
    let td = start_daemon().await;
    let token = td.token();

    let empty = assert_ok(
        &send(&td, client_request("GET", "/api/v2/mcp", token, "web")).await,
        200,
    );
    assert_eq!(empty["servers"], json!([]));

    let added = assert_ok(
        &post_client_json(
            &td,
            "/api/v2/mcp",
            token,
            "web",
            &json!({ "name": "fs", "config": { "command": "/bin/false", "args": ["--flag"] } }),
        )
        .await,
        200,
    );
    assert_eq!(added["name"], "fs");
    assert_eq!(added["transport"], "stdio");
    assert_eq!(added["enabled"], true);
    assert_eq!(added["target"], "/bin/false --flag");
    assert!(added["auth"].is_null());
    let file = std::fs::read_to_string(td.home_dir().join("mcp.json")).expect("mcp.json");
    assert!(
        file.contains("\"fs\"") && file.contains("/bin/false"),
        "{file}"
    );

    let duplicate = post_client_json(
        &td,
        "/api/v2/mcp",
        token,
        "web",
        &json!({ "name": "fs", "config": { "command": "/bin/false" } }),
    )
    .await;
    assert_error(&duplicate, 409, "conflict");
    let bad_name = post_client_json(
        &td,
        "/api/v2/mcp",
        token,
        "web",
        &json!({ "name": "bad name", "config": { "command": "/bin/false" } }),
    )
    .await;
    assert_error(&bad_name, 400, "invalid_request");
    let bad_config = post_client_json(
        &td,
        "/api/v2/mcp",
        token,
        "web",
        &json!({ "name": "other", "config": { "command": 7 } }),
    )
    .await;
    assert_error(&bad_config, 400, "invalid_request");

    let remote = assert_ok(
        &post_client_json(
            &td,
            "/api/v2/mcp",
            token,
            "web",
            &json!({ "name": "remote", "config": { "url": "https://mcp.example.test/mcp", "auth": "oauth" } }),
        )
        .await,
        200,
    );
    assert_eq!(remote["transport"], "http");
    assert_eq!(remote["auth"], "oauth");
    assert_eq!(remote["target"], "https://mcp.example.test/mcp");

    let listed = assert_ok(
        &send(&td, client_request("GET", "/api/v2/mcp", token, "web")).await,
        200,
    );
    let names: Vec<&str> = listed["servers"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|server| server["name"].as_str())
        .collect();
    assert_eq!(names, vec!["fs", "remote"]);

    // Disabling persists in mcp.json.
    let disabled = assert_ok(
        &request_json(
            &td,
            "PATCH",
            "/api/v2/mcp/fs",
            token,
            &json!({ "enabled": false }),
        )
        .await,
        200,
    );
    assert_eq!(disabled["enabled"], false);
    let file = std::fs::read_to_string(td.home_dir().join("mcp.json")).unwrap();
    assert!(file.contains("\"enabled\": false"), "{file}");
    let missing_patch = request_json(
        &td,
        "PATCH",
        "/api/v2/mcp/nope",
        token,
        &json!({ "enabled": true }),
    )
    .await;
    assert_error(&missing_patch, 404, "not_found");

    // The connectivity test answers 200 either way; a failing command reports ok=false.
    let tested = assert_ok(
        &send(
            &td,
            client_request("POST", "/api/v2/mcp/fs/test", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(tested["name"], "fs");
    assert_eq!(tested["ok"], false, "{tested}");
    assert!(tested["error"].as_str().is_some_and(|e| !e.is_empty()));
    assert_eq!(tested["tools"], json!([]));
    assert!(tested["latency_ms"].is_u64());
    let unknown_test = assert_ok(
        &send(
            &td,
            client_request("POST", "/api/v2/mcp/nope/test", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(unknown_test["ok"], false);

    // OAuth status: oauth-configured remote vs stdio; stdio cannot start a login.
    let status = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v2/mcp/remote/auth", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(status["configured"], true);
    assert_eq!(status["pending"], false);
    let stdio_status = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v2/mcp/fs/auth", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(stdio_status["configured"], false);
    assert!(stdio_status["oauth"].is_null());
    let stdio_auth = send(
        &td,
        client_request("POST", "/api/v2/mcp/fs/auth", token, "web"),
    )
    .await;
    assert_error(&stdio_auth, 400, "invalid_request");
    // No stored tokens: revocation is a local no-op that reports the status.
    let revoked = assert_ok(
        &send(
            &td,
            client_request("DELETE", "/api/v2/mcp/remote/auth", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(revoked["configured"], true);
    let missing_status = send(
        &td,
        client_request("GET", "/api/v2/mcp/nope/auth", token, "web"),
    )
    .await;
    assert_error(&missing_status, 404, "not_found");

    let deleted = assert_ok(
        &send(
            &td,
            client_request("DELETE", "/api/v2/mcp/fs", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(deleted["deleted"], "fs");
    let gone = send(
        &td,
        client_request("DELETE", "/api/v2/mcp/fs", token, "web"),
    )
    .await;
    assert_error(&gone, 404, "not_found");

    // Grants: read sessions list servers but cannot mutate or test.
    let (exchange_response, cookie) = exchange(&td, token, Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(&td, HttpRequest::new("GET", "/api/v2/mcp").cookie(&cookie)).await,
        200,
    );
    let denied = send(
        &td,
        HttpRequest::new("POST", "/api/v2/mcp")
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{\"name\":\"x\",\"config\":{\"command\":\"/bin/false\"}}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
}
