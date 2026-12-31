//! FS and upload routes (spec 0025e R42, R44): the path policy refusals and
//! the bounded upload store.

mod common;

use common::{
    HttpRequest, TestDaemon, assert_error, assert_ok, client_request, create_session, exchange,
    post_client_json, send, start_daemon,
};
use serde_json::json;

/// A session bound to a temp workspace with one file inside.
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

fn get_path(td: &TestDaemon, path: &str) -> HttpRequest {
    client_request("GET", path, td.token(), "web")
}

fn encode(text: &str) -> String {
    // tiny base64 encoder for the tests (no extra dependency)
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = text.as_bytes();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let triple = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        out.push(TABLE[(triple >> 18) as usize & 63] as char);
        out.push(TABLE[(triple >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 {
            TABLE[(triple >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[triple as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[tokio::test]
async fn fs_list_read_write_enforce_the_path_policy() {
    let td = start_daemon().await;
    let (id, dir) = workspace(&td, "Fs").await;

    let listed = assert_ok(
        &send(&td, get_path(&td, &format!("/api/v1/sessions/{id}/fs"))).await,
        200,
    );
    let entries = listed["entries"].as_array().expect("entries");
    assert!(
        entries
            .iter()
            .any(|entry| entry["name"] == "notes.txt" && entry["kind"] == "file"),
        "{listed}"
    );

    let read = assert_ok(
        &send(
            &td,
            get_path(
                &td,
                &format!("/api/v1/sessions/{id}/fs/file?path=notes.txt"),
            ),
        )
        .await,
        200,
    );
    assert_eq!(read["content"], "hello workspace\n");
    assert_eq!(read["bytes"], 16);

    // Write: new file, then overwrite requires the flag, then replaces.
    let created = send(
        &td,
        client_request(
            "PUT",
            &format!("/api/v1/sessions/{id}/fs/file"),
            td.token(),
            "web",
        )
        .header("content-type", "application/json")
        .raw_body(serde_json::to_vec(&json!({ "path": "sub/new.txt", "content": "one" })).unwrap()),
    )
    .await;
    assert_ok(&created, 200);
    assert_eq!(
        std::fs::read_to_string(dir.join("sub/new.txt")).expect("file"),
        "one"
    );
    let conflict = send(
        &td,
        client_request(
            "PUT",
            &format!("/api/v1/sessions/{id}/fs/file"),
            td.token(),
            "web",
        )
        .header("content-type", "application/json")
        .raw_body(serde_json::to_vec(&json!({ "path": "sub/new.txt", "content": "two" })).unwrap()),
    )
    .await;
    assert_error(&conflict, 409, "conflict");
    let overwritten = send(
        &td,
        client_request(
            "PUT",
            &format!("/api/v1/sessions/{id}/fs/file"),
            td.token(),
            "web",
        )
        .header("content-type", "application/json")
        .raw_body(
            serde_json::to_vec(
                &json!({ "path": "sub/new.txt", "content": "two", "overwrite": true }),
            )
            .unwrap(),
        ),
    )
    .await;
    assert_ok(&overwritten, 200);
    assert_eq!(
        std::fs::read_to_string(dir.join("sub/new.txt")).expect("file"),
        "two"
    );

    // The policy refuses escapes, hard-denied patterns and sensitive names.
    for (path, verdict) in [
        ("../../../etc/passwd", "outside"),
        ("/etc/passwd", "outside"),
        (".env", "sensitive"),
        ("id_rsa", "sensitive"),
    ] {
        let response = send(
            &td,
            get_path(&td, &format!("/api/v1/sessions/{id}/fs/file?path={path}")),
        )
        .await;
        assert_error(&response, 403, "forbidden_path");
        assert_eq!(
            response.json()["error"]["details"]["verdict"],
            verdict,
            "{path}"
        );
    }
    std::fs::write(dir.join("x.secret"), "k").expect("write");
    // `hard_deny` comes from `[permissions]`; the daemon reads config per
    // request, so writing it here applies to the next call.
    std::fs::write(
        td.home_dir().join("config.toml"),
        "[permissions]\nhard_deny = [\"**/*.secret\"]\n",
    )
    .expect("config");
    let hard = send(
        &td,
        get_path(&td, &format!("/api/v1/sessions/{id}/fs/file?path=x.secret")),
    )
    .await;
    assert_error(&hard, 403, "forbidden_path");
    assert_eq!(hard.json()["error"]["details"]["verdict"], "hard_denied");

    // Binary files are refused; missing files are 404.
    std::fs::write(dir.join("blob.bin"), [0xff, 0xfe, 0x00]).expect("write");
    let binary = send(
        &td,
        get_path(&td, &format!("/api/v1/sessions/{id}/fs/file?path=blob.bin")),
    )
    .await;
    assert_error(&binary, 400, "invalid_request");
    let missing = send(
        &td,
        get_path(&td, &format!("/api/v1/sessions/{id}/fs/file?path=nope.txt")),
    )
    .await;
    assert_error(&missing, 404, "not_found");

    // Read-only sessions can list and read, not write.
    let (exchange_response, cookie) = exchange(&td, td.token(), Some("read")).await;
    assert_ok(&exchange_response, 200);
    assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/fs")).cookie(&cookie),
        )
        .await,
        200,
    );
    let denied = send(
        &td,
        HttpRequest::new("PUT", &format!("/api/v1/sessions/{id}/fs/file"))
            .cookie(&cookie)
            .header("content-type", "application/json")
            .raw_body(b"{\"path\":\"a.txt\",\"content\":\"x\"}".to_vec()),
    )
    .await;
    assert_error(&denied, 403, "forbidden_grant");
    std::fs::remove_dir_all(&dir).ok();
}

#[tokio::test]
async fn uploads_are_bounded_listed_and_downloaded() {
    let td = start_daemon().await;
    let id = create_session(&td, td.token(), "Uploads").await;

    let added = assert_ok(
        &post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/uploads"),
            td.token(),
            "web",
            &json!({ "name": "hello.txt", "data_base64": encode("hi there") }),
        )
        .await,
        200,
    );
    assert_eq!(added["bytes"], 8);
    assert_eq!(added["name"], "hello.txt");
    let upload_id = added["id"].as_str().expect("id").to_string();
    assert_eq!(upload_id.len(), 16);

    let listed = assert_ok(
        &send(
            &td,
            get_path(&td, &format!("/api/v1/sessions/{id}/uploads")),
        )
        .await,
        200,
    );
    assert_eq!(listed["uploads"].as_array().map(Vec::len), Some(1));

    let download = send(
        &td,
        get_path(&td, &format!("/api/v1/sessions/{id}/uploads/{upload_id}")),
    )
    .await;
    assert_eq!(download.status, 200);
    assert_eq!(download.text(), "hi there");
    assert!(
        download
            .header("content-disposition")
            .unwrap_or("")
            .contains("hello.txt")
    );

    assert_error(
        &send(
            &td,
            get_path(
                &td,
                &format!("/api/v1/sessions/{id}/uploads/0000000000000000"),
            ),
        )
        .await,
        404,
        "not_found",
    );
    assert_error(
        &post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/uploads"),
            td.token(),
            "web",
            &json!({ "name": "../escape.txt", "data_base64": encode("x") }),
        )
        .await,
        400,
        "invalid_request",
    );
    assert_error(
        &post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/uploads"),
            td.token(),
            "web",
            &json!({ "name": "bad.txt", "data_base64": "not base64!!" }),
        )
        .await,
        400,
        "invalid_request",
    );
    // The default 2 MiB body limit caps a single decoded upload well below
    // 8 MiB; the route answers 400 before the admission layer closes us off.
    assert_error(
        &post_client_json(
            &td,
            &format!("/api/v1/sessions/{id}/uploads"),
            td.token(),
            "web",
            &json!({ "name": "big.bin", "data_base64": "A".repeat(3 * 1024 * 1024) }),
        )
        .await,
        413,
        "body_too_large",
    );
    // Unknown sessions are 404 before anything is stored.
    assert_error(
        &post_client_json(
            &td,
            "/api/v1/sessions/s-nope/uploads",
            td.token(),
            "web",
            &json!({ "name": "a.txt", "data_base64": encode("x") }),
        )
        .await,
        404,
        "not_found",
    );
}
