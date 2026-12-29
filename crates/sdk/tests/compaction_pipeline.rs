//! W2-02 compaction pipeline tests: prune-before-summary order, fallback
//! summary + epoch reset, ContextEngine seam.

mod compaction_support;

use compaction_support::{MockResponse, harness_in, serve, sse_text};
use omnicode_config::ResolvedCompactionConfig;
use omnicode_providers::Message;
use omnicode_sdk::compaction::{CompactOptions, compact_session_with_engine};
use omnicode_sdk::compaction_engine::{ContextEngine, DefaultContextEngine};
use omnicode_sdk::compaction_prune::{PreparedCompaction, prepare_history};
use omnicode_sdk::instruction_delta;
use serde_json::json;

#[test]
fn prune_before_summary_order_and_no_commit_outside_fence() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = serve(vec![MockResponse::Sse(sse_text("## Objective\n- pruned"))]);
    let harness = harness_in(&dir, &base, "protect_first = 1\nprotect_last = 2");
    let handle = harness.create_session("prune").unwrap();
    let big = format!("line one summary\n{}", "TOOL_SECRET_PAYLOAD ".repeat(2_000));
    handle
        .append_event("prompt_submitted", json!({"text": "start"}))
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({
                "id": "m-1-1",
                "text": "",
                "tool_calls": [{"id": "c1", "name": "Read", "args": {"path": "big.txt"}}],
            }),
        )
        .unwrap();
    handle
        .append_event(
            "tool_result",
            json!({"call_id": "c1", "name": "Read", "output": big, "is_error": false}),
        )
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({"id": "m-1-2", "text": "mid answer"}),
        )
        .unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "second question"}))
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({"id": "m-1-3", "text": "latest answer"}),
        )
        .unwrap();
    // Pure prepare does not mutate input and prunes the middle tool result.
    let events = handle.events().unwrap();
    let history = omnicode_sdk::runtime::history_from_events(&events);
    assert_eq!(history.len(), 6, "{history:?}");
    let resolved = ResolvedCompactionConfig {
        protect_first: 1,
        protect_last: 2,
        ..Default::default()
    };
    let frozen = history.clone();
    let prepared = prepare_history(&history, &resolved, false);
    assert_eq!(history, frozen, "prepare must not mutate input history");
    assert_eq!(prepared.pruned_tool_results, 1);
    assert!(prepared.tokens_saved > 0);
    let pruned_text: String = prepared.messages[2]
        .blocks
        .iter()
        .filter_map(|block| match block {
            omnicode_providers::Block::ToolResult { content, .. } => Some(content.as_str()),
            _ => None,
        })
        .collect();
    assert!(
        pruned_text.contains("tool result pruned: Read returned"),
        "{pruned_text}"
    );
    assert!(!pruned_text.contains("TOOL_SECRET_PAYLOAD"));
    // Actual compaction: only the summary LLM call happens; prune is local.
    let applied = handle.compact_with_instruction(Some("keep notes")).unwrap();
    assert_eq!(applied.kind, "compaction_applied");
    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 1, "prune must not call the model");
    let body = &reqs[0];
    assert!(body.contains("tool result pruned: Read returned"), "{body}");
    assert!(
        !body.contains("TOOL_SECRET_PAYLOAD"),
        "raw tool output leaked"
    );
    assert!(body.contains("keep notes"));
    drop(reqs);
    let events = handle.events().unwrap();
    let started = events
        .iter()
        .find(|e| e.kind == "compaction_started")
        .unwrap();
    assert_eq!(started.payload["pruned_tool_results"], 1);
    assert_eq!(applied.payload["pruned_tool_results"], 1);
    assert!(applied.payload["pruned_tokens"].as_u64().unwrap() > 0);
    // Prune was only applied through the compaction fence; durable raw tool_result remains intact.
    assert!(events.iter().any(|e| {
        e.kind == "tool_result"
            && e.payload["output"]
                .as_str()
                .is_some_and(|out| out.contains("TOOL_SECRET_PAYLOAD"))
    }));
}
#[test]
fn repeated_stall_ends_with_deterministic_fallback_summary_and_resets_epoch() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = serve(vec![
        MockResponse::Sse(String::new()),
        MockResponse::Sse(String::new()),
    ]);
    let harness = harness_in(&dir, &base, "");
    let handle = harness.create_session("fallback").unwrap();
    handle
        .append_event(
            "instructions_updated",
            json!({"initial": true, "delta": {"identity": "initial-hash"}}),
        )
        .unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "build the parser"}))
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({"id": "m-1-1", "text": "parser scaffolded"}),
        )
        .unwrap();
    let applied = handle.compact().unwrap();
    assert_eq!(applied.kind, "compaction_applied");
    assert_eq!(applied.payload["fallback"], true);
    assert_eq!(applied.payload["summary_attempts"], 2);
    let summary = applied.payload["summary"].as_str().unwrap();
    assert!(summary.contains("## Objective"), "{summary}");
    assert!(summary.contains("build the parser"), "{summary}");
    assert!(summary.contains("## Work State"), "{summary}");
    assert!(
        summary.contains("Deterministic fallback summary"),
        "{summary}"
    );
    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 2, "one fallback-chain retry");
    drop(reqs);
    let events = handle.events().unwrap();
    assert!(!events.iter().any(|e| e.kind == "compaction_cancelled"));
    let completed = events
        .iter()
        .find(|e| e.kind == "compaction_completed")
        .expect("compaction completed");
    assert_eq!(completed.payload["fallback"], true);
    // Epoch reset (W0-04): compaction_completed starts a new instruction epoch
    // whose baseline equals the current values.
    let state = instruction_delta::state_from_events(&events).expect("instruction state");
    assert_eq!(state.epoch_start, completed.seq);
    assert_eq!(state.baseline, state.current);
    assert_eq!(
        state.baseline.get("identity").map(String::as_str),
        Some("initial-hash")
    );
}
struct CustomEngine;
impl ContextEngine for CustomEngine {
    fn name(&self) -> &'static str {
        "custom"
    }
    fn prepare(
        &self,
        history: &[Message],
        config: &ResolvedCompactionConfig,
        aggressive: bool,
    ) -> PreparedCompaction {
        DefaultContextEngine.prepare(history, config, aggressive)
    }
    fn fallback_summary(
        &self,
        _history: &[Message],
        _instruction: Option<&str>,
        _reason: Option<&str>,
    ) -> String {
        "## Objective\n- custom engine fallback".into()
    }
}
#[test]
fn context_engine_seam_selects_engine_and_records_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = serve(vec![
        MockResponse::Sse(String::new()),
        MockResponse::Sse(String::new()),
    ]);
    let harness = harness_in(&dir, &base, "");
    let handle = harness.create_session("engine").unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "task"}))
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({"id": "m-1-1", "text": "working"}),
        )
        .unwrap();
    let config = omnicode_config::read_file(&handle.home().join("config.toml"))
        .unwrap()
        .unwrap();
    let options = CompactOptions {
        source: "manual",
        window_tokens: 200_000,
        ..Default::default()
    };
    let applied = compact_session_with_engine(&handle, &config, options, &CustomEngine).unwrap();
    assert_eq!(applied.payload["engine"], "custom");
    assert_eq!(applied.payload["fallback"], true);
    assert!(
        applied.payload["summary"]
            .as_str()
            .unwrap()
            .contains("custom engine fallback")
    );
    assert_eq!(requests.lock().unwrap().len(), 2);
}

#[test]
fn partial_here_compaction_rejoins_verbatim_tail_and_aggressive_omits_recent_context() {
    let dir = tempfile::tempdir().unwrap();
    let (base, _requests) = serve(vec![
        MockResponse::Sse(sse_text("## Objective\n- partial summary")),
        MockResponse::Sse(sse_text("## Objective\n- aggressive summary")),
    ]);
    let harness = harness_in(&dir, &base, "");
    let handle = harness.create_session("partial").unwrap();
    for (index, pair) in [("q1", "a1"), ("q2", "a2"), ("q3", "a3")]
        .iter()
        .enumerate()
    {
        handle
            .append_event("prompt_submitted", json!({"text": pair.0}))
            .unwrap();
        handle
            .append_event(
                "assistant_message",
                json!({"id": format!("m-1-{}", index + 1), "text": pair.1}),
            )
            .unwrap();
    }
    let request = omnicode_sdk::compaction_modes::parse_compact_args("here 1");
    let applied = handle.compact_request(&request).unwrap();
    assert_eq!(applied.payload["partial"], true);
    assert_eq!(applied.payload["compacted_count"], 4);
    let tail = applied.payload["verbatim_tail"].as_array().unwrap();
    assert_eq!(tail.len(), 2);
    let events = handle.events().unwrap();
    let history = omnicode_sdk::runtime::history_from_events(&events);
    assert!(history.iter().any(|m| m.text().contains("partial summary")));
    assert!(history.last().unwrap().text().contains("a3"));
    assert!(
        history.iter().any(|m| m.text().contains("q3")),
        "{history:?}"
    );
    // The tail's user turn is folded into the continuation row at the seam,
    // followed by the verbatim assistant tail (no duplicate q3 in the head).
    assert_eq!(
        history.last().unwrap().role,
        omnicode_providers::Role::Assistant
    );
    let seam = &history[history.len() - 2];
    assert!(seam.text().contains("Context compaction is complete"));
    assert!(seam.text().contains("q3"));
    let q3_count = history.iter().filter(|m| m.text().contains("q3")).count();
    assert_eq!(q3_count, 1, "{history:?}");

    let aggressive = omnicode_sdk::compaction_modes::parse_compact_args("--aggressive");
    let applied = handle.compact_request(&aggressive).unwrap();
    assert_eq!(applied.payload["aggressive"], true);
    assert!(
        applied
            .payload
            .get("recent_context")
            .is_none_or(|v| v.is_null())
    );
    assert!(applied.payload.get("partial").is_none());
}
