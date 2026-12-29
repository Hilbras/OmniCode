//! Overflow-triggered compaction tests (spec 0045b): one compaction before
//! durable output, second overflow terminal.

mod compaction_support;

use compaction_support::{MockResponse, harness_in, serve, sse_text};

fn overflow_sse() -> MockResponse {
    MockResponse::Http(
        400,
        "{\"error\":{\"message\":\"context_length_exceeded: prompt is too long\"}}".into(),
    )
}
#[test]
fn provider_overflow_triggers_one_compaction_then_retries_turn() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = serve(vec![
        overflow_sse(),
        MockResponse::Sse(sse_text("## Objective\n- overflow compacted")),
        MockResponse::Sse(sse_text("after overflow retry")),
    ]);
    let harness = harness_in(&dir, &base, "");
    let handle = harness.create_session("overflow").unwrap();
    let turn = handle.prompt("please continue").unwrap();
    let events = handle.events().unwrap();
    assert!(
        events
            .iter()
            .any(|e| e.kind == "assistant_message" && e.payload["text"] == "after overflow retry"),
        "{events:?}"
    );
    assert!(events.iter().any(|e| {
        e.kind == "compaction_applied"
            && e.payload["summary"]
                .as_str()
                .is_some_and(|s| s.contains("overflow compacted"))
    }));
    let started = events
        .iter()
        .find(|e| e.kind == "compaction_started")
        .expect("compaction started");
    assert_eq!(started.payload["source"], "overflow");
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == "compaction_applied")
            .count(),
        1
    );
    assert!(turn.events.iter().any(|e| e.kind == "compaction_applied"));
    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 3, "prompt + summary + retried prompt");
    assert!(
        reqs[2].contains("The conversation so far has been compacted"),
        "retry must use compacted history: {}",
        reqs[2]
    );
    drop(reqs);
    assert!(handle.active_claim().unwrap().is_none());
    // No overflow cooldown: the retried turn completed.
    assert!(
        !events
            .iter()
            .any(|e| { e.kind == "note" && e.payload.get("compaction_cooldown").is_some() })
    );
}
#[test]
fn second_provider_overflow_is_terminal_without_second_compaction() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = serve(vec![
        overflow_sse(),
        MockResponse::Sse(sse_text("## Objective\n- overflow compacted")),
        overflow_sse(),
    ]);
    let harness = harness_in(&dir, &base, "");
    let handle = harness.create_session("overflow-terminal").unwrap();
    let turn = handle.prompt("please continue").unwrap();
    let outcome = turn
        .events
        .iter()
        .rev()
        .find(|e| e.kind == "note" && e.payload.get("turn_outcome").is_some())
        .map(|e| e.payload["turn_outcome"].as_str().unwrap_or("").to_string())
        .unwrap_or_default();
    assert_eq!(outcome, "failed", "{:?}", turn.events);
    let events = handle.events().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| e.kind == "compaction_applied")
            .count(),
        1,
        "second overflow must not compact again"
    );
    assert_eq!(requests.lock().unwrap().len(), 3);
    // Provider-proven overflow recorded a durable cooldown note.
    let cooldown = events
        .iter()
        .rev()
        .find(|e| e.kind == "note" && e.payload.get("compaction_cooldown").is_some())
        .expect("overflow cooldown note");
    assert_eq!(
        cooldown.payload["compaction_cooldown"]["provider_proven"],
        true
    );
    assert!(handle.active_claim().unwrap().is_none());
}
