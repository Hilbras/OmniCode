//! SDK acceptance tests: Harness, SessionHandle, event cursor, memory channel,
//! approvals, error envelope, schema generation.

use std::sync::Arc;

use omnicode_sdk::approvals::{ApprovalRequest, ApprovalResponse, deny_all};
use omnicode_sdk::channel::{Channel, Dispatcher, MemoryChannel};
use omnicode_sdk::events::EventFilter;
use omnicode_sdk::schema::{contract_schema, schema_to_typescript};
use omnicode_sdk::wire::{Capabilities, Method};
use omnicode_sdk::{Harness, SdkError};
use serde_json::json;

#[test]
fn harness_session_lifecycle() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path()).unwrap();
    let s = harness.create_session("First").unwrap();
    let id = s.id();
    let s2 = harness.get_session(&id).unwrap();
    assert_eq!(s2.meta().title, "First");
    assert_eq!(harness.list_sessions().unwrap().len(), 1);

    // rename
    let renamed = s2.rename("Renamed").unwrap();
    assert_eq!(renamed.title, "Renamed");
    assert_eq!(harness.get_session(&id).unwrap().meta().title, "Renamed");

    // fork copies events
    let fork = harness.fork_session(&id, Some(1)).unwrap();
    assert_ne!(fork.id(), id);
    assert_eq!(fork.meta().forked_from.as_deref(), Some(id.as_str()));
}

#[test]
fn prompt_updates_turn_and_event_cursor_replays() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path()).unwrap();
    let s = harness.create_session("Cursor").unwrap();
    let events = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = events.clone();
    s.on_event(move |e| sink.lock().unwrap().push(e));

    let turn = s.prompt("hello").unwrap();
    assert_eq!(turn.turn, 1);
    assert_eq!(events.lock().unwrap().len(), 1);
    assert_eq!(events.lock().unwrap()[0].kind, "prompt_submitted");

    s.append_event("assistant_message", json!({"text": "hi"}))
        .unwrap();
    s.set_permission("yolo").unwrap();
    assert_eq!(
        s.set_permission("bogus").err().unwrap().category,
        omnicode_sdk::ErrorCategory::Config
    );

    let last = s.last_seq().unwrap();
    assert_eq!(last, 4);
    // cursor replay after seq 1 → 3 events
    let after = s.events_after(1, &EventFilter::all()).unwrap();
    assert_eq!(after.len(), 3);
    assert_eq!(after[0].seq, 2);
    // filtered replay
    let only_msg = s
        .events_after(0, &EventFilter::kinds(&["assistant_message"]))
        .unwrap();
    assert_eq!(only_msg.len(), 1);
    assert_eq!(only_msg[0].payload["text"], "hi");
}

#[test]
fn undo_and_export_roundtrip_through_harness() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path()).unwrap();
    let s = harness.create_session("Exp").unwrap();
    s.prompt("one").unwrap();
    let doc = harness.export_session(&s.id()).unwrap();
    let imported = harness.import_session(&doc).unwrap();
    assert_ne!(imported.id, s.id());
    let h = harness.get_session(&imported.id).unwrap();
    assert_eq!(h.events().unwrap().len(), 2); // session_created + prompt_submitted
    let seq = s.undo().unwrap();
    assert!(seq >= 3);
}

#[test]
fn approval_handler_is_fail_closed_by_default() {
    let req = ApprovalRequest {
        tool_call_id: "c1".into(),
        tool_name: "Bash".into(),
        action: "rm -rf /".into(),
        args: json!({"command": "rm -rf /"}),
        session_id: None,
        turn_id: None,
    };
    let resp = deny_all(req.clone());
    assert!(!resp.is_allowed());
    let custom = |r: ApprovalRequest| {
        if r.tool_name == "Read" {
            ApprovalResponse::allow()
        } else {
            ApprovalResponse::deny("no")
        }
    };
    let read_req = ApprovalRequest {
        tool_name: "Read".into(),
        ..req.clone()
    };
    assert!(custom(read_req).is_allowed());
    assert!(!custom(req.clone()).is_allowed());
    // session-scoped allow
    assert_eq!(
        ApprovalResponse::allow_session().decision,
        omnicode_sdk::ApprovalDecision::AllowSession
    );
}

#[tokio::test]
async fn memory_channel_dispatches_every_method_and_keeps_errors_typed() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Arc::new(Harness::open(dir.path()).unwrap());
    let ch = MemoryChannel::new(harness.clone());

    // capabilities
    let caps: Capabilities =
        serde_json::from_value(ch.call("capabilities", json!({})).await.unwrap()).unwrap();
    assert!(caps.sessions && caps.tools && caps.skills);
    assert_eq!(
        caps.protocol_version,
        omnicode_sdk::wire::SDK_PROTOCOL_VERSION
    );

    // session.create → list → get
    let created = ch
        .call("session.create", json!({"title": "Via RPC"}))
        .await
        .unwrap();
    let id = created["meta"]["id"].as_str().unwrap().to_string();
    let list = ch.call("session.list", json!({})).await.unwrap();
    assert_eq!(list["sessions"].as_array().unwrap().len(), 1);
    let got = ch.call("session.get", json!({"id": id})).await.unwrap();
    assert_eq!(got["meta"]["title"], "Via RPC");

    // prompt + events.after cursor
    let turn = ch
        .call("session.prompt", json!({"id": id, "text": "hi"}))
        .await
        .unwrap();
    assert_eq!(turn["turn"]["turn"], 1);
    let res = ch
        .call("events.after", json!({"id": id, "after": 1}))
        .await
        .unwrap();
    assert_eq!(res["events"].as_array().unwrap().len(), 1);

    // tools + skills listings
    let tools = ch.call("tools.list", json!({})).await.unwrap();
    assert!(tools["tools"].as_array().unwrap().len() >= 10);
    let skills = ch
        .call("skills.list", json!({"cwd": dir.path()}))
        .await
        .unwrap();
    assert!(skills["skills"].as_array().unwrap().is_empty());

    // unknown method → typed config error with code
    let err = ch.call("does.not.exist", json!({})).await.unwrap_err();
    assert_eq!(err.code, "method_not_found");
    assert_eq!(err.category, omnicode_sdk::ErrorCategory::Config);
    // missing param → typed error
    let err = ch.call("session.get", json!({})).await.unwrap_err();
    assert_eq!(err.category, omnicode_sdk::ErrorCategory::Config);
    // unknown session → runtime category
    let err = ch
        .call("session.get", json!({"id": "s-nope"}))
        .await
        .unwrap_err();
    assert_eq!(err.category, omnicode_sdk::ErrorCategory::Runtime);

    // approval.respond echoes the decision
    let resp = ch
        .call("approval.respond", json!({"decision": "allow"}))
        .await
        .unwrap();
    assert_eq!(resp["accepted"], true);
}

#[tokio::test]
async fn jsonrpc_frames_map_to_responses() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Arc::new(Harness::open(dir.path()).unwrap());
    let disp = Dispatcher::new(harness);

    let req = omnicode_sdk::wire::RpcRequest::new(7, "capabilities", json!({}));
    let resp = disp.handle_frame(&req).await;
    assert_eq!(resp.id, Some(json!(7)));
    assert!(resp.error.is_none());
    assert!(resp.result.unwrap()["sessions"] == json!(true));

    let bad = omnicode_sdk::wire::RpcRequest::new(8, "nope", json!({}));
    let resp = disp.handle_frame(&bad).await;
    let err = resp.error.unwrap();
    assert_eq!(err.code, omnicode_sdk::wire::codes::INVALID_PARAMS);
}

#[test]
fn schema_generation_is_stable_and_renders_typescript() {
    let schema = contract_schema();
    assert_eq!(schema["title"], "omnicode-sdk");
    assert_eq!(schema["types"]["SdkError"]["type"], "object");
    assert!(
        schema["methods"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m == "session.prompt")
    );
    let ts = schema_to_typescript(&schema);
    assert!(ts.contains("export interface Capabilities {"));
    assert!(ts.contains("export interface ApprovalRequest {"));
    assert!(ts.contains("export interface SdkError {"));
    assert!(ts.contains("protocol_version: string;"));

    // write_or_check: write then check passes; mutate then check fails
    let dir = tempfile::tempdir().unwrap();
    omnicode_sdk::schema::write_or_check(dir.path(), false).unwrap();
    omnicode_sdk::schema::write_or_check(dir.path(), true).unwrap();
    let ts_path = dir.path().join("sdk-types.ts");
    std::fs::write(&ts_path, "// tampered\n").unwrap();
    assert!(omnicode_sdk::schema::write_or_check(dir.path(), true).is_err());
}

#[test]
fn methods_table_roundtrips() {
    for m in omnicode_sdk::wire::ALL {
        assert_eq!(Method::parse(m.as_str()), Some(*m));
    }
    assert_eq!(Method::parse("nope"), None);
    let err = SdkError::runtime("x").retryable().with_session("s-1");
    assert!(err.retryable);
    assert_eq!(err.session_id.as_deref(), Some("s-1"));
    assert!(err.to_string().contains("runtime_error"));
}
