//! Usage anchor + dual-layer compression threshold tests (spec 0045a).

use omnicode_config::{Config, ResolvedCompactionConfig};
use omnicode_sdk::compaction_core::estimate_tokens_for_messages;
use omnicode_sdk::compaction_thresholds::{
    ThresholdLayer, TokenSource, active_overflow_cooldown, evaluate_gate,
    is_context_overflow_error, latest_overflow_cooldown, record_overflow_cooldown,
    should_defer_preflight_to_real_usage,
};
use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::usage_anchor::{
    anchored_tokens, clear_usage_anchor, load_anchor, persist_from_events, provider_omits_usage,
};
use omnicode_sdk::{Harness, runtime};
use serde_json::{Value, json};

fn ev(seq: u64, kind: &str, payload: Value) -> SdkEvent {
    SdkEvent {
        seq,
        kind: kind.into(),
        ts: 1_000 + seq as i64,
        session_id: "s".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

#[test]
fn anchor_persists_reloads_counts_delta_and_clears() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path()).unwrap();
    let handle = harness.create_session("anchor").unwrap();
    let sid = handle.id();
    handle
        .append_event("prompt_submitted", json!({"text": "hello"}))
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({
                "id": "m-1-1",
                "text": "world",
                "usage": {
                    "input_tokens": 100,
                    "output_tokens": 20,
                    "cache_read_tokens": 10
                },
            }),
        )
        .unwrap();

    let note = persist_from_events(&handle)
        .unwrap()
        .expect("anchor note recorded");
    assert_eq!(note.kind, "note");
    let anchor = &note.payload["usage_anchor"];
    assert_eq!(anchor["prompt_tokens"], 110);
    assert_eq!(anchor["completion_tokens"], 20);
    assert_eq!(anchor["message_count"], 2);
    assert_eq!(anchor["content_fingerprint"].as_str().unwrap().len(), 64);
    assert!(anchor["ts"].as_i64().unwrap() > 0);
    // Repeating without new response is a no-op.
    assert!(persist_from_events(&handle).unwrap().is_none());

    let events = handle.events().unwrap();
    let history = runtime::history_from_events(&events);
    assert_eq!(history.len(), 2);
    let loaded = load_anchor(&events).unwrap();
    assert_eq!(loaded.prompt_tokens, 110);
    assert_eq!(loaded.completion_tokens, 20);
    assert_eq!(anchored_tokens(&events, &history), Some(130));

    // Appended messages count as a rough delta on top of the anchor.
    handle
        .append_event("prompt_submitted", json!({"text": "a follow-up question"}))
        .unwrap();
    let events = handle.events().unwrap();
    let history = runtime::history_from_events(&events);
    let expected = 130 + estimate_tokens_for_messages(&history[2..]);
    assert_eq!(anchored_tokens(&events, &history), Some(expected));

    // Survives restart/reload from the wire log.
    drop(handle);
    drop(harness);
    let harness = Harness::open(dir.path()).unwrap();
    let handle = harness.get_session(&sid).unwrap();
    let events = handle.events().unwrap();
    let anchor = load_anchor(&events).expect("anchor survives reload");
    assert_eq!(anchor.prompt_tokens, 110);
    assert_eq!(anchor.completion_tokens, 20);

    // Explicit clear (reset) appends a null note boundary and drops the anchor.
    let cleared = clear_usage_anchor(&handle).unwrap();
    assert_eq!(cleared.kind, "note");
    assert!(cleared.payload["usage_anchor"].is_null());
    let events = handle.events().unwrap();
    assert!(load_anchor(&events).is_none());
    assert!(anchored_tokens(&events, &runtime::history_from_events(&events)).is_none());

    // Compaction boundaries clear too (applied/undo/fork events).
    let derived = harness.create_session("boundary").unwrap();
    derived
        .append_event("prompt_submitted", json!({"text": "q"}))
        .unwrap();
    derived
        .append_event(
            "assistant_message",
            json!({"id": "m-1-1", "text": "a", "usage": {"input_tokens": 50, "output_tokens": 5}}),
        )
        .unwrap();
    let mut events = derived.events().unwrap();
    assert_eq!(load_anchor(&events).unwrap().prompt_tokens, 50);
    events.push(ev(99, "compaction_applied", json!({"summary": "s"})));
    assert!(load_anchor(&events).is_none());
    let mut undone = derived.events().unwrap();
    undone.push(ev(99, "session_undone", json!({"turn": 1})));
    assert!(load_anchor(&undone).is_none());

    // A tampered prefix fails the persisted anchor fingerprint check (fail
    // closed: no fresh derived anchor is substituted).
    let strict = harness.create_session("strict").unwrap();
    strict
        .append_event("prompt_submitted", json!({"text": "original"}))
        .unwrap();
    strict
        .append_event(
            "assistant_message",
            json!({"id": "m-1-1", "text": "answer", "usage": {"input_tokens": 80, "output_tokens": 10}}),
        )
        .unwrap();
    persist_from_events(&strict)
        .unwrap()
        .expect("strict anchor");
    let mut tampered = strict.events().unwrap();
    for event in &mut tampered {
        if event.kind == "prompt_submitted" {
            event.payload["text"] = json!("tampered");
        }
    }
    let history = runtime::history_from_events(&tampered);
    assert!(load_anchor(&tampered).is_some());
    assert!(anchored_tokens(&tampered, &history).is_none());
}

#[test]
fn defer_then_use_usage_and_heuristic_fallback_without_usage() {
    let config = ResolvedCompactionConfig::default();
    let window = 2_000;
    let big = "x".repeat(8_000); // ~2000 tokens

    // No anchor yet: rough over threshold defers one request for real usage.
    let events = vec![ev(1, "prompt_submitted", json!({"text": big}))];
    let history = runtime::history_from_events(&events);
    assert!(should_defer_preflight_to_real_usage(
        &events,
        &history,
        &config,
        "local",
        "test-model",
        window
    ));
    let gate = evaluate_gate(&events, &history, &config, "local", "test-model", window, 0);
    assert!(!gate.due);
    assert!(gate.deferred);
    assert_eq!(gate.layer, None);
    assert_eq!(gate.source, TokenSource::Heuristic);

    // After a provider response with usage, the anchor drives the gate and
    // never defers.
    let mut with_usage = events.clone();
    with_usage.push(ev(
        2,
        "assistant_message",
        json!({
            "id": "m-1-1",
            "text": "ok",
            "usage": {"input_tokens": 1800, "output_tokens": 500},
        }),
    ));
    let history = runtime::history_from_events(&with_usage);
    let gate = evaluate_gate(
        &with_usage,
        &history,
        &config,
        "local",
        "test-model",
        window,
        0,
    );
    assert!(gate.due);
    assert!(!gate.deferred);
    assert_eq!(gate.layer, Some(ThresholdLayer::Agent));
    assert_eq!(gate.source, TokenSource::Anchor);
    assert_eq!(gate.tokens, 2300);
    assert!(!should_defer_preflight_to_real_usage(
        &with_usage,
        &history,
        &config,
        "local",
        "test-model",
        window
    ));

    // Provider omits usage: deferral stops and heuristic fallback stays.
    let mut no_usage = events.clone();
    no_usage.push(ev(
        2,
        "assistant_message",
        json!({"id": "m-1-1", "text": "ok"}),
    ));
    let history = runtime::history_from_events(&no_usage);
    assert!(provider_omits_usage(&no_usage));
    assert!(!should_defer_preflight_to_real_usage(
        &no_usage,
        &history,
        &config,
        "local",
        "test-model",
        window
    ));
    let gate = evaluate_gate(
        &no_usage,
        &history,
        &config,
        "local",
        "test-model",
        window,
        0,
    );
    assert!(gate.due);
    assert_eq!(gate.source, TokenSource::Heuristic);
    assert_eq!(gate.layer, Some(ThresholdLayer::Agent));

    // Right after compaction the last real reading is stale: defer one request
    // until an assistant response re-anchors usage.
    let after_compaction = vec![
        ev(1, "compaction_applied", json!({"summary": "s"})),
        ev(2, "prompt_submitted", json!({"text": big})),
    ];
    let history = runtime::history_from_events(&after_compaction);
    assert!(should_defer_preflight_to_real_usage(
        &after_compaction,
        &history,
        &config,
        "local",
        "test-model",
        window
    ));
    let gate = evaluate_gate(
        &after_compaction,
        &history,
        &config,
        "local",
        "test-model",
        window,
        0,
    );
    assert!(!gate.due);
    assert!(gate.deferred);
}

#[test]
fn overflow_cooldown_blocks_auto_gate_then_expires_and_clears() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path()).unwrap();
    let handle = harness.create_session("cooldown").unwrap();
    let config = Config::default();
    let now = 1_000_000i64;
    handle
        .append_event("prompt_submitted", json!({"text": "x".repeat(8_000)}))
        .unwrap();
    handle
        .append_event("assistant_message", json!({"id": "m-1-1", "text": "ok"}))
        .unwrap();
    let note = record_overflow_cooldown(
        &handle,
        &config,
        now,
        "context_length_exceeded: prompt is too long",
    )
    .unwrap()
    .expect("cooldown note");
    assert_eq!(note.kind, "note");
    let cooldown = &note.payload["compaction_cooldown"];
    assert_eq!(cooldown["seconds"], 300);
    assert_eq!(cooldown["provider_proven"], true);
    assert_eq!(cooldown["until_ms"], now + 300_000);

    let events = handle.events().unwrap();
    let history = runtime::history_from_events(&events);
    let resolved = config.compaction.resolve();
    let blocked = evaluate_gate(&events, &history, &resolved, "local", "m", 2_000, now);
    assert!(!blocked.due);
    assert!(blocked.cooldown.is_some());
    // Just before expiry still blocked; after expiry the heuristic gate fires
    // again (the latest response omitted usage).
    assert!(active_overflow_cooldown(&events, now + 299_999).is_some());
    assert!(active_overflow_cooldown(&events, now + 300_000).is_none());
    let expired = evaluate_gate(
        &events,
        &history,
        &resolved,
        "local",
        "m",
        2_000,
        now + 300_000,
    );
    assert!(expired.due);
    assert!(expired.cooldown.is_none());

    // Successful compaction clears the cooldown record.
    handle
        .append_event("compaction_completed", json!({}))
        .unwrap();
    let events = handle.events().unwrap();
    assert!(latest_overflow_cooldown(&events).is_none());

    // Disabled cooldown writes nothing.
    let mut disabled = Config::default();
    disabled.compaction.overflow_cooldown_secs = Some(0);
    assert!(
        record_overflow_cooldown(&handle, &disabled, now, "context window exceeded")
            .unwrap()
            .is_none()
    );

    assert!(is_context_overflow_error("Error: context_length_exceeded"));
    assert!(is_context_overflow_error("prompt is too long: 200k tokens"));
    assert!(!is_context_overflow_error("connection reset by peer"));
}
