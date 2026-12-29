//! Auxiliary fallback-ladder tests (spec 0046b): ordered per-task fallback
//! chains, optional main-model fallback and compression-chain routing.

mod auxiliary_support;

use std::sync::{Arc, Mutex};

use auxiliary_support::{MockResponse, harness_in, serve, sse_text};
use omnicode_sdk::{POST_AUXILIARY_CALL, PRE_AUXILIARY_CALL};
use serde_json::json;

#[test]
fn title_follows_configured_fallback_chain_then_optional_main_model() {
    let dir = tempfile::tempdir().unwrap();
    let (main, main_reqs) = serve(vec![
        MockResponse::Sse(sse_text("Main answer.")),
        MockResponse::Sse(sse_text("Main Fallback Title")),
    ]);
    let (aux, aux_reqs) = serve(vec![MockResponse::Http(
        503,
        r#"{"error":"aux down"}"#.into(),
    )]);
    let (aux2, aux2_reqs) = serve(vec![MockResponse::Http(
        503,
        r#"{"error":"aux2 down"}"#.into(),
    )]);
    let extra = format!(
        r#"
[providers.aux2]
base_url = "{aux2}/v1"
auth = "bearer"
api_key_env = "OMNICODE_SDK_W3_AUX_KEY"
allow_private_network = true

[auxiliary.title]
provider = "aux"
model = "aux-title"

[[auxiliary.title.fallback_chain]]
provider = "aux2"
model = "aux2-title"
"#
    );
    let harness = harness_in(&dir, &main, &aux, &extra);
    let handle = harness.create_session("Fallback Title").unwrap();
    let observed = Arc::new(Mutex::new(Vec::new()));
    let sink = observed.clone();
    handle.on_event(move |event| sink.lock().unwrap().push(event));

    handle.prompt("fix the parser").unwrap();

    assert_eq!(handle.meta().title, "Main Fallback Title");
    assert_eq!(aux_reqs.lock().unwrap().len(), 1);
    let aux2_requests = aux2_reqs.lock().unwrap();
    assert_eq!(aux2_requests.len(), 1);
    assert!(
        aux2_requests[0].contains("aux2-title"),
        "{}",
        aux2_requests[0]
    );
    drop(aux2_requests);
    let main_requests = main_reqs.lock().unwrap();
    assert_eq!(main_requests.len(), 2, "turn + main title fallback");
    assert!(main_requests[1].contains("main-model"));
    drop(main_requests);

    let events = observed.lock().unwrap();
    let pres: Vec<_> = events
        .iter()
        .filter(|event| event.kind == PRE_AUXILIARY_CALL)
        .collect();
    let posts: Vec<_> = events
        .iter()
        .filter(|event| event.kind == POST_AUXILIARY_CALL)
        .collect();
    assert_eq!(pres.len(), 3, "{pres:?}");
    let providers: Vec<&str> = pres
        .iter()
        .map(|event| event.payload["provider"].as_str().unwrap())
        .collect();
    let models: Vec<&str> = pres
        .iter()
        .map(|event| event.payload["model"].as_str().unwrap())
        .collect();
    let routes: Vec<&str> = pres
        .iter()
        .map(|event| event.payload["route"].as_str().unwrap())
        .collect();
    assert_eq!(providers, vec!["aux", "aux2", "local"]);
    assert_eq!(models, vec!["aux-title", "aux2-title", "main-model"]);
    assert_eq!(routes, vec!["pinned", "pinned", "auto"]);
    assert_eq!(posts.len(), 3);
    assert_eq!(posts[0].payload["error_type"], "credential_pool_exhausted");
    assert_eq!(posts[1].payload["error_type"], "credential_pool_exhausted");
    assert!(posts[2].payload["error"].is_null());
    for (pre, post) in pres.iter().zip(posts.iter()) {
        assert_eq!(post.payload["request_id"], pre.payload["request_id"]);
    }
}

#[test]
fn fallback_to_main_false_stops_after_configured_chain() {
    let dir = tempfile::tempdir().unwrap();
    let (main, main_reqs) = serve(vec![MockResponse::Sse(sse_text("Main answer."))]);
    let (aux, aux_reqs) = serve(vec![MockResponse::Http(503, r#"{"error":"down"}"#.into())]);
    let extra = r#"
[auxiliary.title]
provider = "aux"
model = "aux-title"
fallback_to_main = false
"#;
    let harness = harness_in(&dir, &main, &aux, extra);
    let handle = harness.create_session("No Main Fallback").unwrap();
    handle.prompt("fix the parser").unwrap();
    assert_eq!(aux_reqs.lock().unwrap().len(), 1);
    assert_eq!(main_reqs.lock().unwrap().len(), 1, "main turn only");
    let meta = harness.get_session(&handle.id()).unwrap().meta();
    assert_eq!(meta.title, "No Main Fallback");
}

#[test]
fn compression_follows_configured_fallback_chain_before_main() {
    let dir = tempfile::tempdir().unwrap();
    let (main, main_reqs) = serve(vec![]);
    let (aux, aux_reqs) = serve(vec![MockResponse::Http(
        503,
        r#"{"error":"aux down"}"#.into(),
    )]);
    let (aux2, aux2_reqs) = serve(vec![MockResponse::Sse(sse_text(
        "## Objective\n- aux2 compacted",
    ))]);
    let extra = format!(
        r#"
[providers.aux2]
base_url = "{aux2}/v1"
auth = "bearer"
api_key_env = "OMNICODE_SDK_W3_AUX_KEY"
allow_private_network = true

[auxiliary.compression]
provider = "aux"
model = "aux-compact"

[[auxiliary.compression.fallback_chain]]
provider = "aux2"
model = "aux2-compact"
"#
    );
    let harness = harness_in(&dir, &main, &aux, &extra);
    let handle = harness.create_session("compression chain").unwrap();
    let observed = Arc::new(Mutex::new(Vec::new()));
    let sink = observed.clone();
    handle.on_event(move |event| sink.lock().unwrap().push(event));
    handle
        .append_event("prompt_submitted", json!({"text": "start"}))
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({"id": "m-1-1", "text": "working"}),
        )
        .unwrap();

    let applied = handle.compact().unwrap();
    assert_eq!(applied.kind, "compaction_applied");
    assert!(
        applied.payload["summary"]
            .as_str()
            .unwrap()
            .contains("aux2 compacted")
    );
    assert_eq!(applied.payload["summary_model"], "aux2/aux2-compact");
    assert_eq!(aux_reqs.lock().unwrap().len(), 1);
    let aux2_requests = aux2_reqs.lock().unwrap();
    assert_eq!(aux2_requests.len(), 1);
    assert!(
        aux2_requests[0].contains("aux2-compact"),
        "{}",
        aux2_requests[0]
    );
    drop(aux2_requests);
    assert!(main_reqs.lock().unwrap().is_empty(), "main not needed");
    let events = observed.lock().unwrap();
    let providers: Vec<&str> = events
        .iter()
        .filter(|event| event.kind == PRE_AUXILIARY_CALL)
        .map(|event| event.payload["provider"].as_str().unwrap())
        .collect();
    assert_eq!(providers, vec!["aux", "aux2"]);
    let post_errors: Vec<bool> = events
        .iter()
        .filter(|event| event.kind == POST_AUXILIARY_CALL)
        .map(|event| !event.payload["error"].is_null())
        .collect();
    assert_eq!(post_errors, vec![true, false]);
}
