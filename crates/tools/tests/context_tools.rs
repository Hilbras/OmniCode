//! Context budget tool tests (spec 0021f).

use std::sync::Arc;

use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

async fn run(
    sched: &Scheduler,
    reg: &Arc<Registry>,
    ctx: &ToolContext,
    name: &str,
    args: Value,
) -> omnicode_tools::ToolResult {
    sched
        .run_one(
            reg,
            &CallRequest {
                call_id: "c".into(),
                name: name.into(),
                args,
            },
            ctx,
        )
        .await
}

#[tokio::test]
async fn context_tools_report_estimate_and_schedule_fresh_window() {
    let dir = tempfile::tempdir().unwrap();
    let sched = Scheduler::new();
    let reg = registry();
    let mut ctx = ToolContext::new(dir.path());
    ctx.facts.insert(
        "context_budget".into(),
        json!({
            "window": 1000,
            "used": 250,
            "measured": 200,
            "estimated": 250,
            "system": 50,
            "messages": 150,
            "tools": 50,
            "measured_input": 160,
            "measured_output": 40
        }),
    );
    let report = run(&sched, &reg, &ctx, "GetContextRemaining", json!({})).await;
    assert!(!report.is_error, "{}", report.content);
    for needle in [
        "context_tokens: 250 (measured 200, estimated 250)",
        "context_window: 1000",
        "remaining_tokens: 750 (against the binding context limit)",
        "breakdown:",
        "  system: 50",
        "  messages: 150",
        "  tools: 50",
        "  measured_input_tokens: 160",
        "  measured_output_tokens: 40",
    ] {
        assert!(
            report.content.contains(needle),
            "missing {needle}\n{}",
            report.content
        );
    }
    assert_eq!(report.metadata.unwrap()["remaining"], 750);

    let unknown = run(
        &sched,
        &reg,
        &ToolContext::new(dir.path()),
        "GetContextRemaining",
        json!({}),
    )
    .await;
    assert!(
        unknown.content.contains("context_window: unknown"),
        "{}",
        unknown.content
    );
    assert!(
        unknown
            .content
            .contains("remaining_tokens: unknown (the model declares no context limit)"),
        "{}",
        unknown.content
    );

    let scheduled = run(&sched, &reg, &ctx, "NewContextWindow", json!({})).await;
    assert!(!scheduled.is_error, "{}", scheduled.content);
    assert!(
        scheduled
            .content
            .contains("Fresh context window scheduled (context was ~250 tokens)."),
        "{}",
        scheduled.content
    );
    let note: Value = serde_json::from_str(scheduled.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["kind"], "new_context_window_requested");
    assert!(note["instruction"].is_null());
    assert_eq!(scheduled.metadata.unwrap()["scheduled"], true);

    let guided = run(
        &sched,
        &reg,
        &ctx,
        "NewContextWindow",
        json!({"instruction": "keep file paths and test commands"}),
    )
    .await;
    let note: Value = serde_json::from_str(guided.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["instruction"], "keep file paths and test commands");

    let too_long = run(
        &sched,
        &reg,
        &ctx,
        "NewContextWindow",
        json!({"instruction": "x".repeat(2001)}),
    )
    .await;
    assert!(
        too_long.is_error && too_long.content.contains("at most 2000"),
        "{}",
        too_long.content
    );
    let not_string = run(
        &sched,
        &reg,
        &ctx,
        "NewContextWindow",
        json!({"instruction": 5}),
    )
    .await;
    assert!(
        not_string.is_error && not_string.content.contains("instruction"),
        "{}",
        not_string.content
    );
}

#[tokio::test]
async fn context_remaining_reports_configured_budget() {
    let dir = tempfile::tempdir().unwrap();
    let sched = Scheduler::new();
    let reg = registry();
    let mut ctx = ToolContext::new(dir.path());
    ctx.facts.insert(
        "context_budget".into(),
        json!({
            "window": 1000,
            "used": 250,
            "measured": 200,
            "estimated": 250,
            "system": 50,
            "messages": 150,
            "tools": 50,
            "measured_input": 160,
            "measured_output": 40
        }),
    );
    ctx.facts.insert(
        "budget".into(),
        json!({
            "session": {
                "tokens": {"used": 280, "limit": 1000, "remaining": 720},
                "turns": {"used": 2, "limit": 5, "remaining": 3},
                "wall_clock": {"used": 2000, "limit": 600000, "remaining": 598000}
            },
            "agent": {
                "tokens": {"used": 280, "limit": 4000, "remaining": 3720}
            }
        }),
    );
    let report = run(&sched, &reg, &ctx, "GetContextRemaining", json!({})).await;
    assert!(!report.is_error, "{}", report.content);
    for needle in [
        "session_budget_tokens: used 280 / 1000 (remaining 720)",
        "session_budget_turns: used 2 / 5 (remaining 3)",
        "session_budget_wall_clock_ms: used 2000 / 600000 (remaining 598000)",
        "agent_budget_tokens: used 280 / 4000 (remaining 3720)",
        "note: estimates, not guarantees; re-check after large tool outputs.",
    ] {
        assert!(
            report.content.contains(needle),
            "missing {needle}\n{}",
            report.content
        );
    }
    let metadata = report.metadata.unwrap();
    assert_eq!(metadata["remaining"], 750);
    assert_eq!(metadata["budget"]["session"]["tokens"]["remaining"], 720);
}
