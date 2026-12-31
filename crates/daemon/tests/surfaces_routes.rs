//! Memory, task, cron, history and runtime routes (spec 0025e R46–R49).

mod common;

use common::{
    HttpRequest, TestDaemon, assert_error, assert_ok, client_request, create_session, exchange,
    post_client_json, send, start_daemon,
};
use serde_json::json;

fn get_path(td: &TestDaemon, path: &str) -> HttpRequest {
    client_request("GET", path, td.token(), "web")
}

async fn workspace(td: &TestDaemon, title: &str) -> (String, std::path::PathBuf) {
    let dir = tempfile::tempdir_in(td.home_dir().parent().unwrap()).expect("workspace");
    let dir = dir.keep();
    let response = post_client_json(
        td,
        "/api/v1/sessions",
        td.token(),
        "web",
        &json!({ "title": title, "work_dir": dir.display().to_string() }),
    )
    .await;
    let id = assert_ok(&response, 201)["session"]["id"]
        .as_str()
        .expect("id")
        .to_string();
    (id, dir)
}

#[tokio::test]
async fn memory_list_confirm_and_forget_follow_the_runtime_flag() {
    let td = start_daemon().await;
    let (id, dir) = workspace(&td, "Memory").await;

    // Memory is on by default; disabling it through the config API is
    // honoured by the very next request and the list says so.
    let enabled = assert_ok(
        &send(&td, get_path(&td, &format!("/api/v1/sessions/{id}/memory"))).await,
        200,
    );
    assert_eq!(enabled["enabled"], true);
    assert_eq!(enabled["records"], json!([]));
    assert_ok(
        &send(
            &td,
            client_request("PUT", "/api/v1/config", td.token(), "web")
                .header("content-type", "application/json")
                .raw_body(b"{\"set\":{\"experimental\":{\"memory\":false}}}".to_vec()),
        )
        .await,
        200,
    );
    let disabled = assert_ok(
        &send(&td, get_path(&td, &format!("/api/v1/sessions/{id}/memory"))).await,
        200,
    );
    assert_eq!(disabled["enabled"], false);
    let missing = send(
        &td,
        get_path(&td, &format!("/api/v1/sessions/{id}/memory/m-1")),
    )
    .await;
    assert_error(&missing, 404, "not_found");
    // Re-enable, then write a memory file directly (tools own memory writes;
    // the daemon only lists, confirms and forgets).
    assert_ok(
        &send(
            &td,
            client_request("PUT", "/api/v1/config", td.token(), "web")
                .header("content-type", "application/json")
                .raw_body(b"{\"set\":{\"experimental\":{\"memory\":true}}}".to_vec()),
        )
        .await,
        200,
    );
    let workspace_id = dir.canonicalize().expect("canonical");
    let memory_dir = td.home_dir().join("memory");
    std::fs::create_dir_all(&memory_dir).expect("memory dir");
    let mut store =
        omnicode_sdk::memory::store::MemoryStore::open_home(td.home_dir()).expect("memory store");
    // Agent provenance starts unverified, which the confirm route raises.
    let draft = omnicode_sdk::memory::MemoryDraft::new(
        "The build uses cargo nextest with one job.",
        omnicode_sdk::memory::MemoryScope::Workspace {
            workspace_id: workspace_id.display().to_string(),
        },
        omnicode_sdk::memory::Provenance::Agent,
    );
    let record = store
        .create(draft, 1_700_000_000_000)
        .expect("create memory");
    let memory_id = record.id.clone();
    // The store is single-writer: release it before the daemon opens it.
    store.close();

    let listed = assert_ok(
        &send(&td, get_path(&td, &format!("/api/v1/sessions/{id}/memory"))).await,
        200,
    );
    assert_eq!(listed["enabled"], true);
    let ids: Vec<&str> = listed["records"]
        .as_array()
        .expect("records")
        .iter()
        .filter_map(|record| record["id"].as_str())
        .collect();
    assert!(ids.contains(&memory_id.as_str()), "{listed}");

    let one = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/sessions/{id}/memory/{memory_id}")),
        )
        .await,
        200,
    );
    assert_eq!(one["record"]["id"], memory_id.as_str());
    assert_eq!(one["record"]["trust"], "unverified");

    let confirmed = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/memory/{memory_id}/confirm"),
            td.token(),
            "web",
            &json!({}),
        )
        .await,
        200,
    );
    assert_eq!(confirmed["outcome"], "confirmed");
    assert_eq!(confirmed["record"]["trust"], "trusted");
    let again = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/memory/{memory_id}/confirm"),
            td.token(),
            "web",
            &json!({}),
        )
        .await,
        200,
    );
    assert_eq!(again["outcome"], "unchanged");

    let forgotten = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/memory/{memory_id}/forget"),
            td.token(),
            "web",
            &json!({ "reason": "wrong" }),
        )
        .await,
        200,
    );
    assert_eq!(forgotten["outcome"], "forgotten");
    assert_eq!(forgotten["record"]["status"], "invalidated");
    let active = assert_ok(
        &send(&td, get_path(&td, &format!("/api/v1/sessions/{id}/memory"))).await,
        200,
    );
    assert_eq!(active["records"], json!([]));
    let all = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/sessions/{id}/memory?status=all")),
        )
        .await,
        200,
    );
    assert_eq!(all["records"].as_array().map(Vec::len), Some(1));

    // Read-only sessions may list memories but not confirm.
    let (exchange_response, cookie) = exchange(&td, td.token(), Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/memory")).cookie(&cookie),
        )
        .await,
        200,
    );
    let denied = send(
        &td,
        HttpRequest::new(
            "POST",
            &format!("/api/v1/sessions/{id}/memory/{memory_id}/confirm"),
        )
        .cookie(&cookie)
        .header("content-type", "application/json")
        .raw_body(b"{}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn tasks_cron_and_runtime_routes_report_the_session() {
    let td = start_daemon().await;
    let id = create_session(&td, td.token(), "Surfaces").await;

    let tasks = assert_ok(
        &send(&td, get_path(&td, &format!("/api/v1/sessions/{id}/tasks"))).await,
        200,
    );
    assert_eq!(tasks["tasks"], json!([]));
    let unknown_stop = assert_ok(
        &send(
            &td,
            client_request(
                "POST",
                &format!("/api/v1/sessions/{id}/tasks/t-nope/stop"),
                td.token(),
                "web",
            ),
        )
        .await,
        200,
    );
    assert_eq!(unknown_stop["stopped"], false);

    let empty = assert_ok(
        &send(&td, get_path(&td, &format!("/api/v1/sessions/{id}/cron"))).await,
        200,
    );
    assert_eq!(empty["jobs"], json!([]));
    assert!(empty["next_fire_at"].is_null());

    let created = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/cron"),
            td.token(),
            "web",
            &json!({ "schedule": "*/15 * * * *", "prompt": "check the build" }),
        )
        .await,
        200,
    );
    let job_id = created["id"].as_str().expect("job id").to_string();
    assert_eq!(created["cron"], "*/15 * * * *");
    assert_eq!(created["recurring"], true);
    let listed = assert_ok(
        &send(&td, get_path(&td, &format!("/api/v1/sessions/{id}/cron"))).await,
        200,
    );
    assert_eq!(listed["jobs"].as_array().map(Vec::len), Some(1));
    assert!(listed["next_fire_at"].is_string());

    let invalid = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/cron"),
        td.token(),
        "web",
        &json!({ "schedule": "not a schedule", "prompt": "x" }),
    )
    .await;
    assert_error(&invalid, 400, "invalid_request");

    let deleted = assert_ok(
        &send(
            &td,
            HttpRequest::new("DELETE", &format!("/api/v1/sessions/{id}/cron/{job_id}"))
                .bearer(td.token())
                .header("x-omnicode-client-id", "web"),
        )
        .await,
        200,
    );
    assert_eq!(deleted["deleted"], job_id.as_str());
    let gone = send(
        &td,
        HttpRequest::new("DELETE", &format!("/api/v1/sessions/{id}/cron/{job_id}"))
            .bearer(td.token())
            .header("x-omnicode-client-id", "web"),
    )
    .await;
    assert_error(&gone, 404, "not_found");

    let runtime = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/sessions/{id}/runtime")),
        )
        .await,
        200,
    );
    assert_eq!(runtime["session_id"], id.as_str());
    assert_eq!(runtime["prompt_running"], false);
    assert!(runtime["last_seq"].is_u64());

    // Unknown sessions are 404 everywhere.
    for path in [
        "/api/v1/sessions/s-nope/tasks",
        "/api/v1/sessions/s-nope/cron",
        "/api/v1/sessions/s-nope/history",
        "/api/v1/sessions/s-nope/runtime",
        "/api/v1/sessions/s-nope/memory",
    ] {
        assert_error(&send(&td, get_path(&td, path)).await, 404, "not_found");
    }
}

#[tokio::test]
async fn history_lists_turns_and_diff_and_restore_honour_the_flag() {
    let td = start_daemon().await;
    let (id, dir) = workspace(&td, "History").await;

    // A turn that writes a file records history when the agent runs; without
    // a provider the turn is record-only, so the list may be empty but the
    // status is always present.
    let history = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/sessions/{id}/history")),
        )
        .await,
        200,
    );
    assert!(history["turns"].is_array());
    assert!(history["status"].is_object(), "{history}");
    let total = history["total"].as_u64().unwrap_or(0);

    if total > 0 {
        let first = history["turns"][0]["turn_seq"].as_u64().expect("turn_seq");
        let diff = assert_ok(
            &send(
                &td,
                get_path(&td, &format!("/api/v1/sessions/{id}/history/{first}")),
            )
            .await,
            200,
        );
        assert!(diff["diff"].is_string());
    }

    // Restore is gated by the experimental flag.
    let restore = send(
        &td,
        client_request(
            "POST",
            &format!("/api/v1/sessions/{id}/history/1/restore"),
            td.token(),
            "web",
        ),
    )
    .await;
    assert_error(&restore, 400, "invalid_request");
    assert!(
        restore.text().contains("file_restore"),
        "{}",
        restore.text()
    );

    let (exchange_response, cookie) = exchange(&td, td.token(), Some("read")).await;
    assert_ok(&exchange_response, 200);
    let denied = send(
        &td,
        HttpRequest::new("POST", &format!("/api/v1/sessions/{id}/history/1/restore"))
            .cookie(&cookie),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
    std::fs::remove_dir_all(&dir).ok();
}
