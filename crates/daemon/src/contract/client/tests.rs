//! Unit tests of the client frame parser (spec 0025c R30).

use super::*;
use serde_json::json;

/// Valid frames carry `type`, which the dispatcher consumes before the
/// typed parse; the payload structs still reject any other unknown key.
#[test]
fn typed_frames_parse_with_the_type_tag_and_reject_unknown_keys() {
    assert_eq!(
        parse_client_frame(&json!({ "type": "ping", "id": "ready" })).unwrap(),
        ClientFrame::Ping {
            id: Some(json!("ready"))
        }
    );
    let subscribe = parse_client_frame(&json!({
        "type": "subscribe",
        "session_id": "s-1",
        "after": 4,
        "kinds": ["log_sync"],
    }))
    .unwrap();
    assert_eq!(
        subscribe,
        ClientFrame::Subscribe {
            session_id: "s-1".into(),
            after: 4,
            kinds: vec!["log_sync".into()],
        }
    );
    let error = parse_client_frame(&json!({ "type": "ping", "id": 1, "bogus": true })).unwrap_err();
    assert_eq!(
        (error.code, error.path.as_deref()),
        ("invalid_request", Some("/bogus"))
    );
    // A missing payload field is named, and so is a mistyped one (from
    // the property schema, since serde's type message names no field).
    let error = parse_client_frame(&json!({ "type": "subscribe" })).unwrap_err();
    assert_eq!(error.path.as_deref(), Some("/session_id"));
    let error = parse_client_frame(&json!({ "type": "subscribe", "session_id": 7 })).unwrap_err();
    assert_eq!(error.path.as_deref(), Some("/session_id"));
    let error = parse_client_frame(&json!(
        { "type": "subscribe", "session_id": "s", "kinds": "log_sync" }
    ))
    .unwrap_err();
    assert_eq!(error.path.as_deref(), Some("/kinds"));
}
