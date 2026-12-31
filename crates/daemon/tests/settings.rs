//! Settings, provider and model routes (spec 0025d R34–R37): layered config
//! view/patch with redaction, provider CRUD, the offline catalog and the
//! runtime check.

mod common;

use common::{
    HttpRequest, HttpResponse, TestDaemon, assert_error, assert_ok, client_request, exchange, send,
    start_daemon,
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

fn provider<'a>(providers: &'a Value, id: &str) -> &'a Value {
    providers["providers"]
        .as_array()
        .expect("providers array")
        .iter()
        .find(|provider| provider["id"] == id)
        .unwrap_or_else(|| panic!("provider {id} missing"))
}

#[tokio::test]
async fn config_get_redacts_and_put_patches_the_user_document() {
    let td = start_daemon().await;
    let token = td.token();
    let initial = assert_ok(
        &send(&td, client_request("GET", "/api/v1/config", token, "web")).await,
        200,
    );
    assert!(initial["sections"]["model"].is_object(), "{initial}");
    assert_eq!(initial["managed"], json!([]));
    assert_eq!(initial["managed_path"], Value::Null);
    assert!(
        initial["user_path"]
            .as_str()
            .unwrap()
            .ends_with("config.toml")
    );

    let patched = assert_ok(
        &request_json(
            &td,
            "PUT",
            "/api/v1/config",
            token,
            &json!({ "set": { "model": { "model": "demo-model" } } }),
        )
        .await,
        200,
    );
    assert_eq!(patched["sections"]["model"]["model"], "demo-model");
    // The patch merges: untouched fields of the section keep their value.
    assert_eq!(
        patched["sections"]["model"]["provider"],
        initial["sections"]["model"]["provider"]
    );
    let file = std::fs::read_to_string(td.home_dir().join("config.toml")).expect("config.toml");
    assert!(
        file.contains("[model]") && file.contains("demo-model"),
        "{file}"
    );

    // Validation failures leave the document untouched.
    let unknown_field = request_json(
        &td,
        "PUT",
        "/api/v1/config",
        token,
        &json!({ "set": { "model": { "bogus": 1 } } }),
    )
    .await;
    assert_error(&unknown_field, 400, "invalid_request");
    let unknown_section = request_json(
        &td,
        "PUT",
        "/api/v1/config",
        token,
        &json!({ "set": { "nope": {} } }),
    )
    .await;
    assert_error(&unknown_section, 400, "invalid_request");
    let null_value = request_json(
        &td,
        "PUT",
        "/api/v1/config",
        token,
        &json!({ "set": { "model": { "model": null } } }),
    )
    .await;
    assert_error(&null_value, 400, "invalid_request");
    let unknown_key = request_json(
        &td,
        "PUT",
        "/api/v1/config",
        token,
        &json!({ "set": {}, "extra": true }),
    )
    .await;
    assert_error(&unknown_key, 400, "invalid_json");

    // `unset` removes a dotted path.
    let cleared = assert_ok(
        &request_json(
            &td,
            "PUT",
            "/api/v1/config",
            token,
            &json!({ "unset": ["model.model"] }),
        )
        .await,
        200,
    );
    assert_eq!(cleared["sections"]["model"]["model"], "");

    // Secrets never leave the daemon, even when the user document holds one.
    std::fs::write(
        td.home_dir().join("config.toml"),
        "[providers.custom]\nbase_url = \"https://custom.test\"\nauth = \"bearer\"\n\n[providers.custom.custom_headers]\nx-api-key = \"hdr-secret\"\n",
    )
    .expect("config");
    let redacted = send(&td, client_request("GET", "/api/v1/config", token, "web")).await;
    assert_ok(&redacted, 200);
    assert!(
        !redacted.text().contains("hdr-secret"),
        "{}",
        redacted.text()
    );
    let data = redacted.json();
    assert_eq!(
        data["data"]["sections"]["providers"]["custom"]["custom_headers"]["x-api-key"],
        "[redacted]"
    );

    // Read-only sessions may read but not patch.
    let (exchange_response, cookie) = exchange(&td, token, Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/config").cookie(&cookie),
        )
        .await,
        200,
    );
    let denied = send(
        &td,
        HttpRequest::new("PUT", "/api/v1/config")
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{\"set\":{\"model\":{\"model\":\"x\"}}}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
}

#[tokio::test]
async fn providers_crud_catalog_check_and_grants() {
    let td = start_daemon().await;
    let token = td.token();

    let listed = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v1/providers", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(listed["managed"], false);
    let anthropic = provider(&listed, "anthropic");
    assert_eq!(anthropic["preset"], true);
    assert_eq!(anthropic["configured"], false);
    assert!(
        anthropic["base_url"]
            .as_str()
            .unwrap()
            .starts_with("https://")
    );

    let created = request_json(
        &td,
        "POST",
        "/api/v1/providers",
        token,
        &json!({
            "id": "acme",
            "base_url": "https://api.acme.test/v1",
            "wire": "openai-chat",
            "api_key": "sk-acme-secret-123",
            "models": ["a-1"],
            "allow_private_network": false,
        }),
    )
    .await;
    let view = assert_ok(&created, 200);
    assert_eq!(view["id"], "acme");
    assert_eq!(view["configured"], true);
    assert_eq!(view["has_key"], true);
    assert_eq!(view["wire"], "openai-chat");
    assert_eq!(view["auth"], "bearer");
    assert_eq!(view["models"], json!(["a-1"]));
    assert!(!created.text().contains("sk-acme-secret-123"));
    let config_toml = std::fs::read_to_string(td.home_dir().join("config.toml")).unwrap();
    assert!(config_toml.contains("[providers.acme]"), "{config_toml}");
    assert!(!config_toml.contains("sk-acme-secret-123"));

    let duplicate = request_json(
        &td,
        "POST",
        "/api/v1/providers",
        token,
        &json!({ "id": "acme", "base_url": "https://api.acme.test/v1" }),
    )
    .await;
    assert_error(&duplicate, 409, "conflict");
    let bad_url = request_json(
        &td,
        "POST",
        "/api/v1/providers",
        token,
        &json!({ "id": "other", "base_url": "not a url" }),
    )
    .await;
    assert_error(&bad_url, 400, "invalid_request");

    // Offline catalog and known models.
    let catalog = assert_ok(
        &send(&td, client_request("GET", "/api/v1/models", token, "web")).await,
        200,
    );
    assert_eq!(catalog["default"], Value::Null);
    let acme = catalog["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "acme")
        .expect("acme in catalog");
    assert_eq!(acme["models"][0]["alias"], "acme/a-1");
    let known = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v1/providers/acme/models", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(known["models"], json!(["a-1"]));
    assert_eq!(known["saved"], false);
    let missing = send(
        &td,
        client_request("GET", "/api/v1/providers/nope/models", token, "web"),
    )
    .await;
    assert_error(&missing, 404, "not_found");

    // Runtime check: resolves with the stored credential and the given model.
    let check = assert_ok(
        &request_json(
            &td,
            "POST",
            "/api/v1/providers/acme/check",
            token,
            &json!({ "model": "a-9" }),
        )
        .await,
        200,
    );
    assert_eq!(check["ok"], true, "{check}");
    assert_eq!(check["model"], "a-9");
    assert_eq!(check["has_key"], true);
    assert!(check["error"].is_null());

    // Patching: new auth, empty key removes the credential, models replaced.
    let patched = assert_ok(
        &request_json(
            &td,
            "PATCH",
            "/api/v1/providers/acme",
            token,
            &json!({ "auth": "bearer", "api_key": "", "models": ["a-1", "a-2"] }),
        )
        .await,
        200,
    );
    assert_eq!(patched["has_key"], false);
    assert_eq!(patched["models"], json!(["a-1", "a-2"]));
    let no_key = assert_ok(
        &request_json(
            &td,
            "POST",
            "/api/v1/providers/acme/check",
            token,
            &json!({}),
        )
        .await,
        200,
    );
    assert_eq!(no_key["ok"], false);
    assert!(!no_key["error"].as_str().unwrap().is_empty());
    let preset_patch = assert_ok(
        &request_json(
            &td,
            "PATCH",
            "/api/v1/providers/anthropic",
            token,
            &json!({ "models": ["claude-test"] }),
        )
        .await,
        200,
    );
    assert_eq!(preset_patch["configured"], true);
    assert_eq!(preset_patch["models"], json!(["claude-test"]));

    // Removing returns to the preset state; an unconfigured preset is 404.
    let deleted = assert_ok(
        &send(
            &td,
            client_request("DELETE", "/api/v1/providers/acme", token, "web"),
        )
        .await,
        200,
    );
    assert_eq!(deleted["deleted"], "acme");
    let gone = send(
        &td,
        client_request("DELETE", "/api/v1/providers/acme", token, "web"),
    )
    .await;
    assert_error(&gone, 404, "not_found");
    let after = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v1/providers", token, "web"),
        )
        .await,
        200,
    );
    assert!(
        !after["providers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["id"] == "acme")
    );

    // Grants: read sessions can read the catalog and check, but not mutate.
    let (exchange_response, cookie) = exchange(&td, token, Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", "/api/v1/providers").cookie(&cookie),
        )
        .await,
        200,
    );
    let denied = send(
        &td,
        HttpRequest::new("POST", "/api/v1/providers")
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{\"id\":\"x\",\"base_url\":\"https://x.test\"}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
    let denied_refresh = send(
        &td,
        HttpRequest::new("POST", "/api/v1/models/refresh").cookie(&cookie),
    )
    .await;
    assert_error(&denied_refresh, 403, "forbidden_grant");
}
