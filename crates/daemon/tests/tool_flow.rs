//! Real Write approval/deny + file history diff/restore through the daemon
//! (spec 0056 R8–R10).

mod common;

use common::provider::{MockProvider, text_step, tool_call_step};
use common::turn::{
    connect_ws, create_session, event_kinds, prompt_with_approval, start_daemon_with_provider,
};
use common::{HttpRequest, assert_ok, send};
use serde_json::json;

#[tokio::test]
async fn real_tool_approval_deny_history_and_restore() {
    let provider = MockProvider::start(vec![
        tool_call_step("call_read", "Read", json!({ "path": "chk-tool.txt" })),
        tool_call_step(
            "call_write",
            "Write",
            json!({ "path": "chk-tool.txt", "content": "from daemon tool\n" }),
        ),
        text_step("CHK_TOOL_DONE"),
        tool_call_step(
            "call_denied",
            "Write",
            json!({ "path": "chk-denied.txt", "content": "must not exist\n" }),
        ),
        text_step("CHK_DENIED_DONE"),
    ]);
    let (td, work) = start_daemon_with_provider(&provider, "manual", true).await;
    std::fs::write(work.join("chk-tool.txt"), "before tool\n").unwrap();
    let id = create_session(&td, &work, "Tool approval").await;
    let mut ws = connect_ws(&td, &id).await;

    let (first, frame) =
        prompt_with_approval(&td, &mut ws, &id, "update chk-tool.txt", "allow").await;
    assert_eq!(frame["request"]["args"]["path"], "chk-tool.txt", "{frame}");
    let data = assert_ok(&first, 200);
    assert!(
        data["turn"]["events"]
            .as_array()
            .is_some_and(|events| events.iter().any(|event| {
                event["kind"] == "assistant_message" && event["payload"]["text"] == "CHK_TOOL_DONE"
            })),
        "{data}"
    );
    assert_eq!(
        std::fs::read_to_string(work.join("chk-tool.txt")).unwrap(),
        "from daemon tool\n"
    );

    let events = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/events?limit=500"))
                .bearer(td.token()),
        )
        .await,
        200,
    );
    let kinds = event_kinds(&events["events"]);
    for expected in [
        "approval_decided",
        "tool_call",
        "tool_result",
        "assistant_message",
    ] {
        assert!(
            kinds.iter().any(|kind| kind == expected),
            "missing {expected} in {kinds:?}"
        );
    }

    let history = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/history")).bearer(td.token()),
        )
        .await,
        200,
    );
    let turn = history["turns"]
        .as_array()
        .and_then(|turns| {
            turns.iter().find(|record| {
                record["files"].as_array().is_some_and(|files| {
                    files.iter().any(|file| {
                        file["path"]
                            .as_str()
                            .is_some_and(|path| path.ends_with("chk-tool.txt"))
                    })
                })
            })
        })
        .unwrap_or_else(|| panic!("history missing chk-tool.txt: {history}"));
    let turn_seq = turn["turn_seq"].as_u64().expect("turn_seq");
    let diff = assert_ok(
        &send(
            &td,
            HttpRequest::new("GET", &format!("/api/v1/sessions/{id}/history/{turn_seq}"))
                .bearer(td.token()),
        )
        .await,
        200,
    );
    assert!(
        diff["diff"]
            .as_str()
            .unwrap_or("")
            .contains("from daemon tool"),
        "{diff}"
    );

    // Modify the file, then restore the turn's pre-image via the HTTP route.
    // Restore the turn immediately: the route snapshots are drift-checked
    // against the recorded after-image, so the restore rewrites the pre-image.
    let restored = send(
        &td,
        HttpRequest::new(
            "POST",
            &format!("/api/v1/sessions/{id}/history/{turn_seq}/restore"),
        )
        .bearer(td.token()),
    )
    .await;
    let restored = assert_ok(&restored, 200);
    assert!(
        restored["outcomes"].to_string().contains("restored"),
        "{restored}"
    );
    let read = assert_ok(
        &send(
            &td,
            HttpRequest::new(
                "GET",
                &format!("/api/v1/sessions/{id}/fs/file?path=chk-tool.txt"),
            )
            .bearer(td.token()),
        )
        .await,
        200,
    );
    assert_eq!(read["content"], "before tool\n");

    // Denied approval: no file is created, provider gets the denial and the
    // turn still settles with its final text.
    let (second, denied_frame) =
        prompt_with_approval(&td, &mut ws, &id, "create chk-denied.txt", "deny").await;
    assert_eq!(
        denied_frame["request"]["args"]["path"], "chk-denied.txt",
        "{denied_frame}"
    );
    let second = assert_ok(&second, 200);
    assert!(
        second["turn"]["events"]
            .as_array()
            .is_some_and(|events| events.iter().any(|event| {
                event["kind"] == "assistant_message"
                    && event["payload"]["text"] == "CHK_DENIED_DONE"
            })),
        "{second}"
    );
    assert!(!work.join("chk-denied.txt").exists());
    let requests = provider.requests();
    assert_eq!(requests.len(), 5);
    let last = requests[4].to_string().to_lowercase();
    assert!(
        last.contains("deny")
            || last.contains("denied")
            || last.contains("reject")
            || last.contains("not allowed")
            || last.contains("approval"),
        "tool denial should reach the provider: {}",
        requests[4]
    );
}
