//! Managed-tier behaviour over the settings routes (spec 0025d R34–R35).
//! The managed document path comes from the process environment, so this
//! test lives in its own binary (one process per test under nextest, and no
//! other config test shares this process under `cargo test`).

mod common;

use common::{assert_error, assert_ok, client_request, send, start_daemon};
use serde_json::json;

#[tokio::test]
async fn managed_sections_are_effective_reported_and_locked() {
    let managed_dir = tempfile::tempdir().expect("tempdir");
    let managed = managed_dir.path().join("managed.toml");
    std::fs::write(
        &managed,
        "[model]\nmodel = \"locked-model\"\n\n[[policy.statements]]\neffect = \"deny\"\naction = \"provider.use\"\nresource = \"anthropic\"\n",
    )
    .expect("managed config");
    // SAFETY: this integration test binary runs a single test; the variable is
    // set once before any request and never removed.
    unsafe {
        std::env::set_var("OMNICODE_MANAGED_CONFIG", &managed);
    }

    let td = start_daemon().await;
    let token = td.token();

    // The effective document shows the managed value; the user file is empty.
    let initial = assert_ok(
        &send(&td, client_request("GET", "/api/v1/config", token, "web")).await,
        200,
    );
    assert_eq!(initial["sections"]["model"]["model"], "locked-model");
    assert_eq!(initial["managed"], json!(["model", "policy"]));
    assert_eq!(
        initial["managed_path"],
        managed.display().to_string().as_str()
    );
    assert!(!td.home_dir().join("config.toml").exists());

    // A managed section cannot be set or unset: 403 managed_policy, nothing written.
    let locked = send(
        &td,
        client_request("PUT", "/api/v1/config", token, "web")
            .header("content-type", "application/json")
            .raw_body(b"{\"set\":{\"model\":{\"model\":\"mine\"}}}".to_vec()),
    )
    .await;
    assert_error(&locked, 403, "managed_policy");
    let locked_unset = send(
        &td,
        client_request("PUT", "/api/v1/config", token, "web")
            .header("content-type", "application/json")
            .raw_body(b"{\"unset\":[\"model.model\"]}".to_vec()),
    )
    .await;
    assert_error(&locked_unset, 403, "managed_policy");
    assert!(!td.home_dir().join("config.toml").exists());

    // Unmanaged sections still patch, and the managed value stays effective.
    let patched = assert_ok(
        &send(
            &td,
            client_request("PUT", "/api/v1/config", token, "web")
                .header("content-type", "application/json")
                .raw_body(b"{\"set\":{\"compaction\":{\"keep_tokens\":7}}}".to_vec()),
        )
        .await,
        200,
    );
    assert_eq!(patched["sections"]["compaction"]["keep_tokens"], 7);
    assert_eq!(patched["sections"]["model"]["model"], "locked-model");
    let user_text = std::fs::read_to_string(td.home_dir().join("config.toml")).unwrap();
    assert!(!user_text.contains("locked-model"), "{user_text}");

    // The managed policy denies provider use at runtime: the check reports it.
    let denied_check = assert_ok(
        &send(
            &td,
            client_request("POST", "/api/v1/providers/anthropic/check", token, "web")
                .header("content-type", "application/json")
                .raw_body(b"{}".to_vec()),
        )
        .await,
        200,
    );
    assert_eq!(denied_check["ok"], false);
    assert!(
        denied_check["error"]
            .as_str()
            .unwrap()
            .contains("denied by configuration policy"),
        "{denied_check}"
    );
    let listed = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v1/providers", token, "web"),
        )
        .await,
        200,
    );
    let anthropic = listed["providers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == "anthropic")
        .expect("anthropic");
    assert_eq!(anthropic["denied"], true);
    assert_eq!(anthropic["base_url"], "https://api.anthropic.com");
}
