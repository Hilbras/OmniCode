//! Generated-contract drift gates and the typed wire contract (spec 0025c).

mod common;

use std::path::PathBuf;
use std::time::Duration;

use common::start_daemon;
use common::ws::WsClient;
use omnicode_daemon::asyncapi::{self, Direction, FRAMES};
use omnicode_daemon::contract::*;
use omnicode_daemon::error::ApiErrorCode;
use omnicode_daemon::openapi;
use omnicode_daemon::openapi_routes::routes;
use omnicode_daemon::schema;
use schemars::JsonSchema;
use serde_json::{Value, json};

fn specs_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../specs/daemon")
}

fn properties<T: JsonSchema>() -> Vec<String> {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or(Value::Null)["properties"]
        .as_object()
        .map(|properties| properties.keys().cloned().collect())
        .unwrap_or_default()
}

/// Collect every `#/components/...` reference in a schema document.
fn collect_references(value: &Value, refs: &mut Vec<String>) {
    match value {
        Value::String(text) if text.starts_with("#/components/") => refs.push(text.clone()),
        Value::Array(items) => items.iter().for_each(|item| collect_references(item, refs)),
        Value::Object(map) => map.values().for_each(|item| collect_references(item, refs)),
        _ => {}
    }
}

/// Every `#/components/...` reference in `doc` must resolve.
fn assert_references_resolve(doc: &Value) {
    let mut refs = Vec::new();
    collect_references(doc, &mut refs);
    assert!(!refs.is_empty(), "document has no component references");
    for reference in &refs {
        assert!(
            doc.pointer(&reference[1..]).is_some(),
            "dangling reference {reference}"
        );
    }
}

#[test]
fn generated_contract_files_are_current() {
    schema::write_or_check(&specs_dir(), true)
        .expect("committed contract files are current; run `omnicode daemon schema`");
}

#[test]
fn openapi_lists_every_route_and_every_error_code() {
    let doc = openapi::document();
    assert_eq!(doc["openapi"], "3.1.0");
    let paths = doc["paths"].as_object().expect("paths");
    let operations: Vec<&Value> = paths
        .values()
        .filter_map(|path| path.as_object())
        .flat_map(|operations| operations.values())
        .collect();
    assert_eq!(
        operations.len(),
        routes().count(),
        "one operation per route"
    );
    for operation in &operations {
        assert!(operation["operationId"].is_string());
        assert!(operation["responses"]["429"]["$ref"].is_string());
        assert!(operation["responses"]["500"]["$ref"].is_string());
        assert!(operation["summary"].as_str().is_some_and(|s| !s.is_empty()));
    }
    for route in routes() {
        let operation = &doc["paths"][route.path][route.method];
        for status in route.statuses() {
            assert!(
                operation["responses"][status.to_string()].is_object(),
                "{} {} lacks response {status}",
                route.method,
                route.path
            );
        }
        match route.access {
            omnicode_daemon::openapi::Access::Public => {
                assert_eq!(operation["security"], json![{}]);
            }
            omnicode_daemon::openapi::Access::Grant(grant) => {
                assert_eq!(operation["x-required-grant"], grant.as_str());
                assert!(operation.get("security").is_none(), "inherits security");
            }
        }
    }
    let codes = doc["x-error-codes"].as_object().expect("error table");
    for code in ApiErrorCode::ALL {
        assert_eq!(codes[code.as_str()]["status"], code.status().as_u16());
    }
    assert_references_resolve(&doc);
}

#[test]
fn asyncapi_and_typescript_cover_every_frame() {
    let doc = asyncapi::document();
    assert_eq!(doc["asyncapi"], "2.6.0");
    let publish = doc["channels"]["/ws"]["publish"]["message"]["oneOf"]
        .as_array()
        .expect("client frames");
    let subscribe = doc["channels"]["/ws"]["subscribe"]["message"]["oneOf"]
        .as_array()
        .expect("server frames");
    assert_eq!(
        publish.len(),
        asyncapi::names(Direction::ClientToServer).len()
    );
    assert_eq!(
        subscribe.len(),
        asyncapi::names(Direction::ServerToClient).len()
    );
    for spec in FRAMES {
        let schema = &doc["components"]["schemas"][spec.name];
        assert_eq!(
            schema["properties"]["type"]["const"], spec.wire,
            "{}",
            spec.name
        );
        assert!(
            schema["required"]
                .as_array()
                .is_some_and(|required| required.contains(&json!("type")))
        );
    }
    assert_references_resolve(&doc);

    let ts = omnicode_daemon::typescript::client();
    for spec in FRAMES {
        assert!(
            ts.contains(&format!("export interface {} {{", spec.name)),
            "{}",
            spec.name
        );
    }
    assert!(ts.contains("export type ClientFrame = PingFrame | SubscribeFrame"));
    assert!(ts.contains("export type ServerFrame = PongFrame | SubscribedFrame"));
    let http_ts = omnicode_daemon::typescript::client_http();
    for name in [
        "Envelope<T>",
        "ErrorEnvelope",
        "SessionView",
        "SdkEvent",
        "MessagesResponse",
    ] {
        assert!(http_ts.contains(name), "client-http.ts lacks {name}");
    }
}

#[test]
fn client_key_table_matches_frame_structs() {
    let mut table: Vec<(String, Vec<String>)> = client_frame_types()
        .iter()
        .map(|(wire, keys)| {
            (
                wire.to_string(),
                keys.iter().map(|k| k.to_string()).collect(),
            )
        })
        .collect();
    for (_wire, keys) in &mut table {
        keys.retain(|key| key != "type" && key != "approval_id");
    }
    let sorted = |mut keys: Vec<String>| {
        keys.sort();
        keys
    };
    for (wire, keys) in table {
        let expected = match wire.as_str() {
            "ping" => properties::<PingFrame>(),
            "subscribe" => properties::<SubscribeFrame>(),
            "unsubscribe" => properties::<UnsubscribeFrame>(),
            "approval_decision" | "approval_response" => properties::<ApprovalDecisionFrame>(),
            "question_answer" => properties::<QuestionAnswerFrame>(),
            "terminal_attach" => properties::<TerminalAttachFrame>(),
            "terminal_detach" => properties::<TerminalDetachFrame>(),
            other => panic!("table names unknown frame type {other}"),
        };
        assert_eq!(sorted(keys), sorted(expected), "{wire}");
    }
}

#[test]
fn client_frames_parse_or_name_the_offending_key() {
    let parse = |frame: &Value| parse_client_frame(frame);

    assert_eq!(
        parse(&json!({ "type": "ping", "id": 7 })).unwrap(),
        ClientFrame::Ping { id: Some(json!(7)) }
    );
    assert_eq!(
        parse(&json!({ "type": "subscribe", "session_id": "s-1", "after": 3 })).unwrap(),
        ClientFrame::Subscribe {
            session_id: "s-1".into(),
            after: 3,
            kinds: vec![]
        }
    );
    assert_eq!(
        parse(&json!({ "type": "subscribe", "session_id": "s-1", "kinds": ["tool_call"] }))
            .unwrap(),
        ClientFrame::Subscribe {
            session_id: "s-1".into(),
            after: 0,
            kinds: vec!["tool_call".into()]
        }
    );
    // `approval_response` + `approval_id` remain accepted aliases.
    assert_eq!(
        parse(&json!({ "type": "approval_response", "approval_id": "a-1", "decision": "deny" }))
            .unwrap(),
        ClientFrame::ApprovalDecision {
            id: "a-1".into(),
            decision: omnicode_sdk::approvals::ApprovalDecision::Deny,
            reason: None
        }
    );
    let dismissed =
        parse(&json!({ "type": "question_answer", "id": "q-1", "dismissed": true })).unwrap();
    assert!(matches!(
        dismissed,
        ClientFrame::QuestionAnswer { id, answer: omnicode_sdk::approvals::QuestionAnswer::Dismissed }
            if id == "q-1"
    ));

    // Rejections carry the JSON pointer of the offender.
    let unknown =
        parse(&json!({ "type": "subscribe", "session_id": "s-1", "bogus": 1 })).unwrap_err();
    assert_eq!(unknown.code, "invalid_request");
    assert_eq!(unknown.path.as_deref(), Some("/bogus"));
    assert!(unknown.message.contains("unknown key 'bogus'"));
    let nested = parse(&json!({ "type": "question_answer", "id": "q", "answers": { "a/b~c": 1 } }))
        .unwrap_err();
    assert_eq!(nested.path.as_deref(), Some("/answers/a~1b~0c"));
    let missing = parse(&json!({ "id": 5 })).unwrap_err();
    assert_eq!(missing.path.as_deref(), Some("/type"));
    let absent = parse(&json!({ "type": "question_answer", "id": "q" })).unwrap_err();
    assert_eq!(absent.path.as_deref(), Some("/answers"));
    let no_session = parse(&json!({ "type": "subscribe" })).unwrap_err();
    assert_eq!(no_session.path.as_deref(), Some("/session_id"));
    let wrong_type =
        parse(&json!({ "type": "subscribe", "session_id": "s", "after": "x" })).unwrap_err();
    assert_eq!(wrong_type.path.as_deref(), Some("/after"));
    let unknown_type = parse(&json!({ "type": "bogus" })).unwrap_err();
    assert_eq!(unknown_type.code, "invalid_request");
    assert!(unknown_type.message.contains("unknown frame type 'bogus'"));
    assert!(parse(&json!("text")).is_err());
    let frame = unknown.to_error_frame();
    let text: Value = serde_json::from_str(&frame.to_text()).unwrap();
    assert_eq!(
        text,
        json!({ "type": "error", "code": "invalid_request", "message": unknown.message, "path": "/bogus" })
    );
}

#[test]
fn server_frames_carry_the_type_tag_and_omit_absent_optionals() {
    let resolved = ServerFrame::ApprovalResolved(ApprovalResolvedFrame {
        id: "a-1".into(),
        session_id: "s-1".into(),
        decision: omnicode_sdk::approvals::ApprovalDecision::Deny,
        reason: None,
        decided_by: None,
        timed_out: Some(true),
    });
    let text = resolved.to_text();
    assert!(
        text.starts_with("{\"type\":\"approval_resolved\""),
        "{text}"
    );
    let value: Value = serde_json::from_str(&text).unwrap();
    assert!(value.get("reason").is_none());
    assert!(value.get("decided_by").is_none());
    assert_eq!(value["timed_out"], true);
    // The frame round-trips through the typed contract.
    let back: ServerFrame = serde_json::from_value(value).unwrap();
    assert_eq!(back, resolved);

    let error = ServerFrame::Error(ErrorFrame {
        code: "invalid_request".into(),
        message: "bad".into(),
        path: Some("/x".into()),
    });
    let value: Value = serde_json::from_str(&error.to_text()).unwrap();
    assert_eq!(value["path"], "/x");

    let event = EventFrame {
        session_id: "s-1".into(),
        event: omnicode_sdk::events::SdkEvent {
            seq: 4,
            kind: "tool_call".into(),
            ts: 9,
            session_id: "s-1".into(),
            agent_id: "main".into(),
            payload: json!({}),
            hash: String::new(),
        },
    };
    let value: Value = serde_json::from_str(&ServerFrame::Event(event).to_text()).unwrap();
    assert_eq!(value["type"], "event");
    assert_eq!(value["event"]["seq"], 4);
}

#[tokio::test]
async fn ws_client_frames_reject_unknown_keys_with_path_and_stay_open() {
    let td = start_daemon().await;
    let ticket = WsClient::ticket(&td, td.token(), Some("web")).await;
    let mut ws = WsClient::connect_ticket(&td, &ticket)
        .await
        .expect("upgrade");
    ws.ready().await;

    ws.send_json(&json!({ "type": "subscribe", "session_id": "s-x", "bogus": 1 }))
        .await;
    let error = ws
        .recv_type("error", Duration::from_secs(2))
        .await
        .expect("error frame");
    assert_eq!(error["code"], "invalid_request");
    assert_eq!(error["path"], "/bogus");

    ws.send_json(&json!({ "type": "question_answer", "id": "q-1", "answers": { "Q1": 3 } }))
        .await;
    let error = ws
        .recv_type("error", Duration::from_secs(2))
        .await
        .expect("error frame");
    assert_eq!(error["path"], "/answers/Q1");

    // Still connected: pongs bypass the event queue entirely.
    ws.send_json(&json!({ "type": "ping", "id": "open" })).await;
    let pong = ws
        .recv_type("pong", Duration::from_secs(2))
        .await
        .expect("pong");
    assert_eq!(pong["id"], "open");
}
