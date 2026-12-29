//! Auxiliary model observer hooks, title and compression delegation tests
//! (spec 0046a).

mod auxiliary_support;

use std::sync::{Arc, Mutex};

use auxiliary_support::{MockResponse, harness_in, read_config, serve, sse_text};
use omnicode_sdk::{POST_AUXILIARY_CALL, PRE_AUXILIARY_CALL, generate_title_if_configured};
use serde_json::json;

#[test]
fn title_generation_uses_pinned_aux_provider_and_emits_observer_events() {
    let dir = tempfile::tempdir().unwrap();
    let (main, main_reqs) = serve(vec![MockResponse::Sse(sse_text("Main answer."))]);
    let (aux, aux_reqs) = serve(vec![MockResponse::Sse(sse_text(
        "Title: \"Aux Parser Title\"",
    ))]);
    let harness = harness_in(
        &dir,
        &main,
        &aux,
        "[auxiliary.title]\nprovider = \"aux\"\nmodel = \"aux-title\"\neffort = \"low\"\n",
    );
    let handle = harness.create_session("New Session").unwrap();
    let observed = Arc::new(Mutex::new(Vec::new()));
    let sink = observed.clone();
    handle.on_event(move |event| sink.lock().unwrap().push(event));

    handle.prompt("fix the parser").unwrap();

    assert_eq!(handle.meta().title, "Aux Parser Title");
    let aux_requests = aux_reqs.lock().unwrap();
    assert_eq!(aux_requests.len(), 1, "{aux_requests:?}");
    assert!(aux_requests[0].contains("aux-title"), "{}", aux_requests[0]);
    assert!(
        aux_requests[0].contains("fix the parser"),
        "{}",
        aux_requests[0]
    );
    drop(aux_requests);
    let main_requests = main_reqs.lock().unwrap();
    assert_eq!(
        main_requests.len(),
        1,
        "title must not hit the main provider"
    );
    assert!(
        main_requests[0].contains("main-model"),
        "{}",
        main_requests[0]
    );
    assert!(!main_requests[0].contains("aux-title"));
    drop(main_requests);

    let events = observed.lock().unwrap();
    let aux_events: Vec<_> = events
        .iter()
        .filter(|event| event.kind == PRE_AUXILIARY_CALL || event.kind == POST_AUXILIARY_CALL)
        .collect();
    assert_eq!(aux_events.len(), 2, "{aux_events:?}");
    assert_eq!(aux_events[0].kind, PRE_AUXILIARY_CALL);
    assert_eq!(aux_events[1].kind, POST_AUXILIARY_CALL);
    let pre = &aux_events[0].payload;
    let post = &aux_events[1].payload;
    assert_eq!(pre["aux_task"], "title");
    assert_eq!(pre["provider"], "aux");
    assert_eq!(pre["model"], "aux-title");
    assert_eq!(pre["route"], "pinned");
    assert_eq!(post["request_id"], pre["request_id"]);
    assert!(post["error"].is_null());
    assert_eq!(post["usage"]["input_tokens"], 1200);
    assert_eq!(post["usage"]["output_tokens"], 300);
    assert_eq!(post["finish_reason"], "end_turn");
    assert_eq!(post["assistant_content_chars"], 25);
    assert!(events.iter().all(|event| event.kind != "hook_decision"));
    assert!(
        events
            .iter()
            .any(|event| event.kind == "session_renamed" && event.payload["source"] == "auxiliary")
    );
}

#[test]
fn auxiliary_call_fires_no_main_loop_hooks_and_observer_panic_is_fail_open() {
    let dir = tempfile::tempdir().unwrap();
    let (main, _main_reqs) = serve(vec![]);
    let (aux, aux_reqs) = serve(vec![MockResponse::Sse(sse_text("Quiet Title"))]);
    let hook_log = dir.path().join("hooks.log");
    let extra = format!(
        r#"
[[hooks]]
event = "UserPromptSubmit"
command = "printf 'ups\\n' >> {log}"
timeout = 5

[[hooks]]
event = "TurnStarted"
command = "printf 'started\\n' >> {log}"
timeout = 5

[[hooks]]
event = "PreToolUse"
command = "printf 'pre\\n' >> {log}"
timeout = 5

[[hooks]]
event = "Stop"
command = "printf 'stop\\n' >> {log}"
timeout = 5

[auxiliary.title]
provider = "aux"
model = "aux-title"
"#,
        log = hook_log.display()
    );
    let harness = harness_in(&dir, &main, &aux, &extra);
    let handle = harness.create_session("Hook Isolation").unwrap();
    let observed = Arc::new(Mutex::new(Vec::new()));
    let sink = observed.clone();
    handle.on_event(move |event| sink.lock().unwrap().push(event));
    // A panicking observer must not abort the auxiliary call.
    handle.on_event(|event| {
        if event.kind == PRE_AUXILIARY_CALL {
            panic!("observer exploded");
        }
    });
    handle
        .append_event(
            "prompt_submitted",
            json!({"text": "investigate parser bug"}),
        )
        .unwrap();

    let config = read_config(handle.home());
    let generated = generate_title_if_configured(&handle, &config).expect("generated title event");
    assert_eq!(generated.kind, "session_renamed");
    assert_eq!(generated.payload["source"], "auxiliary");
    assert_eq!(handle.meta().title, "Quiet Title");
    assert_eq!(aux_reqs.lock().unwrap().len(), 1);
    assert!(
        !hook_log.exists(),
        "auxiliary call must not fire main-loop hooks: {:?}",
        std::fs::read_to_string(&hook_log).ok()
    );
    let events = handle.events().unwrap();
    assert!(
        events.iter().all(|event| event.kind != "hook_decision"),
        "{events:?}"
    );
    // Calling again is idempotent while the generated title already exists.
    assert!(generate_title_if_configured(&handle, &config).is_none());
    assert_eq!(aux_reqs.lock().unwrap().len(), 1);
    let observed = observed.lock().unwrap();
    let pre = observed
        .iter()
        .find(|event| event.kind == PRE_AUXILIARY_CALL)
        .expect("pre event");
    let post = observed
        .iter()
        .find(|event| event.kind == POST_AUXILIARY_CALL)
        .expect("post event");
    assert_eq!(pre.payload["aux_task"], "title");
    assert_eq!(pre.payload["provider"], "aux");
    assert_eq!(pre.payload["model"], "aux-title");
    assert_eq!(post.payload["request_id"], pre.payload["request_id"]);
}

#[test]
fn compression_uses_pinned_aux_provider_and_emits_observer_events() {
    let dir = tempfile::tempdir().unwrap();
    let (main, main_reqs) = serve(vec![]);
    let (aux, aux_reqs) = serve(vec![MockResponse::Sse(sse_text(
        "## Objective\n- Aux summarized",
    ))]);
    let harness = harness_in(
        &dir,
        &main,
        &aux,
        "[auxiliary.compression]\nprovider = \"aux\"\nmodel = \"aux-compact\"\neffort = \"low\"\n",
    );
    let handle = harness.create_session("aux compression").unwrap();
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

    let applied = handle
        .compact_with_instruction(Some("keep api notes"))
        .unwrap();
    assert_eq!(applied.kind, "compaction_applied");
    assert!(
        applied.payload["summary"]
            .as_str()
            .unwrap()
            .contains("Aux summarized"),
        "{}",
        applied.payload["summary"]
    );
    assert_eq!(applied.payload["summary_model"], "aux/aux-compact");
    let aux_requests = aux_reqs.lock().unwrap();
    assert_eq!(aux_requests.len(), 1, "{aux_requests:?}");
    assert!(
        aux_requests[0].contains("aux-compact"),
        "{}",
        aux_requests[0]
    );
    assert!(aux_requests[0].contains("keep api notes"));
    assert!(main_reqs.lock().unwrap().is_empty());

    let events = observed.lock().unwrap();
    let aux_events: Vec<_> = events
        .iter()
        .filter(|event| event.kind == PRE_AUXILIARY_CALL || event.kind == POST_AUXILIARY_CALL)
        .collect();
    assert_eq!(aux_events.len(), 2, "{aux_events:?}");
    let pre = &aux_events[0].payload;
    let post = &aux_events[1].payload;
    assert_eq!(pre["aux_task"], "compression");
    assert_eq!(pre["provider"], "aux");
    assert_eq!(pre["model"], "aux-compact");
    assert_eq!(pre["route"], "pinned");
    assert!(post["error"].is_null());
    assert_eq!(post["request_id"], pre["request_id"]);
}

#[test]
fn compression_falls_back_to_main_model_when_pinned_aux_fails() {
    let dir = tempfile::tempdir().unwrap();
    let (main, main_reqs) = serve(vec![MockResponse::Sse(sse_text(
        "## Objective\n- Main fallback",
    ))]);
    let (aux, aux_reqs) = serve(vec![MockResponse::Http(
        500,
        r#"{"error":{"message":"aux down"}}"#.into(),
    )]);
    let harness = harness_in(
        &dir,
        &main,
        &aux,
        "[auxiliary.compression]\nprovider = \"aux\"\nmodel = \"aux-compact\"\n",
    );
    let handle = harness.create_session("aux fallback").unwrap();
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
            .contains("Main fallback"),
        "{}",
        applied.payload["summary"]
    );
    assert_eq!(applied.payload["summary_model"], "local/main-model");
    assert_eq!(aux_reqs.lock().unwrap().len(), 1);
    let main_requests = main_reqs.lock().unwrap();
    assert_eq!(main_requests.len(), 1, "{main_requests:?}");
    assert!(main_requests[0].contains("main-model"));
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
    assert_eq!(pres.len(), 2, "{pres:?}");
    assert_eq!(pres[0].payload["provider"], "aux");
    assert_eq!(pres[0].payload["route"], "pinned");
    assert_eq!(pres[1].payload["provider"], "local");
    assert_eq!(pres[1].payload["model"], "main-model");
    assert_eq!(pres[1].payload["route"], "auto");
    assert_eq!(posts.len(), 2);
    assert!(!posts[0].payload["error"].is_null());
    assert_eq!(posts[0].payload["error_type"], "credential_pool_exhausted");
    assert!(posts[1].payload["error"].is_null());
}
