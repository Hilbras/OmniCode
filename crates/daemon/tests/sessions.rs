//! Session HTTP lifecycle, archive/restore and validation routes.

mod common;

use common::{
    assert_error, assert_ok, client_request, create_session, post_client_json, send, start_daemon,
};
use serde_json::{Value, json};

#[tokio::test]
async fn session_lifecycle_routes_patch_fork_undo_export_import_delete() {
    let td = start_daemon().await;
    let token = td.token();
    let home = td.home_dir();

    let created = post_client_json(
        &td,
        "/api/v1/sessions",
        token,
        "cli-1",
        &json!({ "title": "Alpha" }),
    )
    .await;
    let session = assert_ok(&created, 201)["session"].clone();
    let id = session["id"].as_str().expect("id").to_string();
    assert_eq!(session["title"], "Alpha");
    assert_eq!(session["archived"], false);
    assert_eq!(session["prompt_running"], false);
    assert_eq!(session["plan_mode"], false);
    assert!(session["last_seq"].as_u64().unwrap_or(0) >= 1);
    assert!(session["profile"].is_null());

    let list = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v1/sessions", token, "cli-1"),
        )
        .await,
        200,
    );
    assert!(
        list["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|session| session["id"] == id.as_str())
    );

    let fetched = assert_ok(
        &send(
            &td,
            client_request("GET", &format!("/api/v1/sessions/{id}"), token, "cli-1"),
        )
        .await,
        200,
    );
    assert_eq!(fetched["session"]["title"], "Alpha");

    // Patch title, profile/agent config, model, permission mode, plan mode.
    let patched = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}"),
        token,
        "cli-1",
        &json!({ "title": "Beta" }),
    )
    .await;
    assert!(
        patched.status == 405,
        "POST patch must not exist: {}",
        patched.text()
    );
    let patch = send(
        &td,
        client_request("PATCH", &format!("/api/v1/sessions/{id}"), token, "cli-1")
            .header("content-type", "application/json")
            .raw_body(
                serde_json::to_vec(&json!({
                    "title": "Beta",
                    "profile": "coder",
                    "agent_file": "agents/coder.md",
                    "model": "anthropic/claude-sonnet-4-5",
                    "permission_mode": "auto",
                    "plan_mode": true
                }))
                .unwrap(),
            ),
    )
    .await;
    let session = assert_ok(&patch, 200)["session"].clone();
    assert_eq!(session["title"], "Beta");
    assert_eq!(session["permission_mode"], "auto");
    assert_eq!(session["plan_mode"], true);
    assert_eq!(session["profile"]["name"], "coder");
    assert_eq!(session["profile"]["file"], "agents/coder.md");

    // Validation errors.
    let bad_mode = send(
        &td,
        client_request("PATCH", &format!("/api/v1/sessions/{id}"), token, "cli-1")
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({ "permission_mode": "wild" })).unwrap()),
    )
    .await;
    assert_error(&bad_mode, 400, "invalid_request");
    let bad_profile = send(
        &td,
        client_request("PATCH", &format!("/api/v1/sessions/{id}"), token, "cli-1")
            .header("content-type", "application/json")
            .raw_body(serde_json::to_vec(&json!({ "agent_file": "a.md" })).unwrap()),
    )
    .await;
    assert_error(&bad_profile, 400, "invalid_request");

    // Durable events recorded for the patch.
    let events = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                &format!("/api/v1/sessions/{id}/events?after=0"),
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    let kinds: Vec<&str> = events["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert!(kinds.contains(&"agent_profile_bound"), "{kinds:?}");
    assert!(kinds.contains(&"session_renamed"), "{kinds:?}");
    assert!(kinds.contains(&"note"), "{kinds:?}");

    // Fork at seq.
    let forked = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/fork"),
        token,
        "cli-1",
        &json!({ "at_seq": 2 }),
    )
    .await;
    let fork = assert_ok(&forked, 200)["session"].clone();
    let fork_id = fork["id"].as_str().expect("fork id").to_string();
    assert_ne!(fork_id, id);
    assert_eq!(fork["forked_from"], id);
    assert_eq!(fork["fork_at_seq"], 2);

    // Undo appends a durable marker.
    let undone = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/undo"),
        token,
        "cli-1",
        &json!({}),
    )
    .await;
    assert!(assert_ok(&undone, 200)["seq"].as_u64().unwrap() > 0);
    let undone_events = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                &format!("/api/v1/sessions/{id}/events?kinds=session_undone"),
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    assert_eq!(undone_events["events"].as_array().unwrap().len(), 1);

    // Export → import creates a new session.
    let exported = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                &format!("/api/v1/sessions/{id}/export"),
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    let document = exported["document"].clone();
    assert!(document.is_object(), "{document}");
    let imported = post_client_json(
        &td,
        "/api/v1/sessions/import",
        token,
        "cli-1",
        &json!({ "document": document }),
    )
    .await;
    let imported = assert_ok(&imported, 200)["session"].clone();
    assert_eq!(imported["title"], "Beta");
    assert!(imported["id"].as_str().is_some());

    // Delete removes the session directory; subsequent reads are 404.
    let deleted = send(
        &td,
        client_request(
            "DELETE",
            &format!("/api/v1/sessions/{fork_id}"),
            token,
            "cli-1",
        ),
    )
    .await;
    assert_eq!(assert_ok(&deleted, 200)["deleted"], fork_id);
    assert!(!home.join("sessions").join(&fork_id).exists());
    let missing = send(
        &td,
        client_request(
            "GET",
            &format!("/api/v1/sessions/{fork_id}"),
            token,
            "cli-1",
        ),
    )
    .await;
    assert_error(&missing, 404, "not_found");
}

#[tokio::test]
async fn archive_restore_hides_and_shows_sessions_in_v1_and_v2() {
    let td = start_daemon().await;
    let token = td.token();
    let id = create_session(&td, token, "Archivable").await;

    let archived = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/archive"),
        token,
        "cli-1",
        &json!({}),
    )
    .await;
    let data = assert_ok(&archived, 200);
    assert_eq!(data["session"]["archived"], true);
    assert_eq!(data["event"]["kind"], "note");
    assert_eq!(data["event"]["payload"]["archived"], true);

    let ids = |data: &Value| -> Vec<String> {
        data["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|session| session["id"].as_str().map(str::to_string))
            .collect()
    };
    let visible = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v1/sessions", token, "cli-1"),
        )
        .await,
        200,
    );
    assert!(!ids(&visible).contains(&id));
    let all = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                "/api/v1/sessions?include_archived=true",
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    assert!(ids(&all).contains(&id));
    let v2_all = assert_ok(
        &send(
            &td,
            client_request(
                "GET",
                "/api/v2/sessions?include_archived=true",
                token,
                "cli-1",
            ),
        )
        .await,
        200,
    );
    assert!(ids(&v2_all).contains(&id));

    // Restore via v2, archive via v2, restore via v1.
    let restored = post_client_json(
        &td,
        &format!("/api/v2/sessions/{id}/restore"),
        token,
        "cli-1",
        &json!({}),
    )
    .await;
    assert_eq!(assert_ok(&restored, 200)["session"]["archived"], false);
    let visible = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v1/sessions", token, "cli-1"),
        )
        .await,
        200,
    );
    assert!(ids(&visible).contains(&id));

    let archived_v2 = post_client_json(
        &td,
        &format!("/api/v2/sessions/{id}/archive"),
        token,
        "cli-1",
        &json!({}),
    )
    .await;
    assert_eq!(assert_ok(&archived_v2, 200)["session"]["archived"], true);
    let visible = assert_ok(
        &send(
            &td,
            client_request("GET", "/api/v2/sessions", token, "cli-1"),
        )
        .await,
        200,
    );
    assert!(!ids(&visible).contains(&id));
    let restored_v1 = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/restore"),
        token,
        "cli-1",
        &json!({}),
    )
    .await;
    assert_eq!(assert_ok(&restored_v1, 200)["session"]["archived"], false);
}
