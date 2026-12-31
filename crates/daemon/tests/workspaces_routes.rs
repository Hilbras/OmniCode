//! Workspace routes (spec 0025e R43): effective additional roots, `/add-dir`
//! and removal, and a new root taking effect for the FS routes.

mod common;

use common::{
    HttpRequest, TestDaemon, assert_error, assert_ok, client_request, post_client_json, send,
    start_daemon,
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
    std::fs::write(dir.join("notes.txt"), "hello workspace\n").expect("write");
    (id, dir)
}

#[tokio::test]
async fn workspaces_add_list_and_remove_local_dirs() {
    let td = start_daemon().await;
    let (id, dir) = workspace(&td, "Ws").await;
    let extra = tempfile::tempdir_in(td.home_dir().parent().unwrap()).expect("extra");
    let extra_path = extra.path().canonicalize().expect("canonical");

    let initial = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/sessions/{id}/workspaces")),
        )
        .await,
        200,
    );
    assert_eq!(initial["additional_dirs"], json!([]));
    assert_eq!(initial["work_dir"], dir.display().to_string().as_str());

    let added = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/workspaces"),
            td.token(),
            "web",
            &json!({ "path": extra_path.display().to_string() }),
        )
        .await,
        200,
    );
    assert_eq!(
        added["additional_dirs"],
        json!([extra_path.display().to_string()])
    );
    assert_eq!(added["local_dirs"].as_array().map(Vec::len), Some(1));
    let local = std::fs::read_to_string(dir.join(".omnicode/local.toml")).expect("local.toml");
    assert!(local.contains("additional_dirs"), "{local}");

    // A path added to the workspace becomes readable through the FS route.
    std::fs::write(extra_path.join("outside.txt"), "now inside").expect("write");
    let read = assert_ok(
        &send(
            &td,
            get_path(
                &td,
                &format!(
                    "/api/v1/sessions/{id}/fs/file?path={}",
                    extra_path.join("outside.txt").display()
                ),
            ),
        )
        .await,
        200,
    );
    assert_eq!(read["content"], "now inside");

    let missing = post_client_json(
        &td,
        &format!("/api/v1/sessions/{id}/workspaces"),
        td.token(),
        "web",
        &json!({ "path": "/definitely/not/here" }),
    )
    .await;
    assert_error(&missing, 400, "invalid_request");

    let removed = send(
        &td,
        HttpRequest::new(
            "DELETE",
            &format!(
                "/api/v1/sessions/{id}/workspaces?path={}",
                extra_path.display()
            ),
        )
        .bearer(td.token())
        .header("x-omnicode-client-id", "web"),
    )
    .await;
    let removed = assert_ok(&removed, 200);
    assert_eq!(removed["additional_dirs"], json!([]));
    let gone = send(
        &td,
        HttpRequest::new(
            "DELETE",
            &format!(
                "/api/v1/sessions/{id}/workspaces?path={}",
                extra_path.display()
            ),
        )
        .bearer(td.token())
        .header("x-omnicode-client-id", "web"),
    )
    .await;
    assert_error(&gone, 404, "not_found");
    std::fs::remove_dir_all(&dir).ok();
}
