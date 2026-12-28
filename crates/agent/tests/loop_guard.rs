//! Loop guard tests (spec 0018b): stall nudge, repeat breaker, text loop, runaway.

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use common::{Scripted, done_event, events_of};
use omnicode_agent::limits::{GuardConfig, MAX_OUTPUT_TOKENS};
use omnicode_agent::{AgentConfig, TurnOutcome, run_turn};
use omnicode_providers::{Block, Message, Role, StopReason, StreamEvent, Usage};
use omnicode_tools::builtins::registry;
use serde_json::json;

fn usage(out: u64) -> StreamEvent {
    StreamEvent::Usage(Usage {
        input_tokens: 1,
        output_tokens: out,
        ..Default::default()
    })
}

fn text_step(text: &str) -> Vec<StreamEvent> {
    vec![StreamEvent::TextDelta { text: text.into() }, done_event()]
}

fn repeated_read_step() -> Vec<StreamEvent> {
    vec![
        StreamEvent::ToolCall {
            id: "c1".into(),
            name: "Read".into(),
            args: json!({"path": "/definitely/missing/loop.txt"}),
        },
        done_event(),
    ]
}

fn config() -> AgentConfig {
    let mut cfg = AgentConfig::new("/tmp", "test-model");
    cfg.permission_mode = "yolo".into();
    cfg
}

#[tokio::test]
async fn repeated_tool_call_reminds_then_hard_stops() {
    let mut cfg = config();
    cfg.max_steps = 10;
    let hooks = Scripted::new(vec![
        repeated_read_step(),
        repeated_read_step(),
        repeated_read_step(),
        repeated_read_step(),
        repeated_read_step(),
    ]);
    let mut history = vec![Message::user("loop")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::GuardStopped);
    assert_eq!(result.steps, 4);
    assert_eq!(hooks.requests.lock().unwrap().len(), 4);
    let reminders = events_of(&result, "reminder_injected");
    assert_eq!(reminders.len(), 1, "{:?}", result.events);
    assert_eq!(reminders[0].payload["source"], "repeat_breaker");
    let stopped = events_of(&result, "guard_stopped");
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].payload["guard"], "repeat_breaker");
    assert_eq!(events_of(&result, "tool_call").len(), 3);
    // The 4th repeated call was never executed, but the reminder row followed
    // the previous tool result and preceded the final model step.
    assert!(history.iter().any(|m| {
        m.role == Role::User && m.text().contains("same tool call has been repeated")
    }));
}

#[tokio::test]
async fn repeat_breaker_can_be_disabled() {
    let mut cfg = config();
    cfg.max_steps = 5;
    cfg.guards.repeat_breaker = false;
    let hooks = Scripted::new(vec![
        repeated_read_step(),
        repeated_read_step(),
        repeated_read_step(),
        repeated_read_step(),
        repeated_read_step(),
    ]);
    let mut history = vec![Message::user("loop")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::MaxSteps);
    assert!(events_of(&result, "guard_stopped").is_empty());
    assert!(events_of(&result, "reminder_injected").is_empty());
}

#[tokio::test]
async fn repeated_text_loop_reminds_then_stops() {
    let phrase = "alpha beta gamma delta epsilon zeta eta theta";
    let looping = format!("{phrase} {phrase} {phrase}");
    let mut cfg = config();
    cfg.max_steps = 6;
    let hooks = Scripted::new(vec![
        text_step(&looping),
        text_step(&looping),
        text_step(&looping),
    ]);
    let mut history = vec![Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::GuardStopped);
    assert_eq!(result.steps, 2);
    let reminders = events_of(&result, "reminder_injected");
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].payload["source"], "text_loop");
    let stopped = events_of(&result, "guard_stopped");
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].payload["guard"], "text_loop");
}

#[tokio::test]
async fn stall_guard_nudges_intent_ack_at_most_twice_then_completes() {
    let intent = "I checked the files. Next I'll update the parser.";
    let intent_two = "I updated the parser. Now I'll run the checks.";
    let mut cfg = config();
    cfg.max_steps = 6;
    let hooks = Scripted::new(vec![
        text_step(intent),
        text_step(intent_two),
        text_step("All done — tests pass."),
    ]);
    let mut history = vec![Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 3);
    assert_eq!(hooks.requests.lock().unwrap().len(), 3);
    let reminders = events_of(&result, "reminder_injected");
    assert_eq!(reminders.len(), 2);
    assert!(reminders.iter().all(|r| r.payload["source"] == "stall"));
    assert!(
        history
            .iter()
            .any(|m| m.text().contains("Continue the task now"))
    );

    // Disabled stall guard: the first intent-ack text completes immediately.
    let mut off = config();
    off.guards.stall_guard = false;
    let hooks = Scripted::new(vec![text_step(intent)]);
    let mut history = vec![Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&off, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 1);
    assert!(events_of(&result, "reminder_injected").is_empty());
}

#[tokio::test]
async fn runaway_output_reminds_at_80_percent_then_stops_at_cap() {
    let mut cfg = config();
    cfg.max_steps = 5;
    cfg.guards.max_output_tokens = 100;
    assert_idle_guard_shape(&cfg.guards);
    let step1 = vec![
        StreamEvent::ToolCall {
            id: "c1".into(),
            name: "Read".into(),
            args: json!({"path": "/definitely/missing/runaway.txt"}),
        },
        usage(80),
        done_event(),
    ];
    let step2 = vec![
        StreamEvent::TextDelta {
            text: "wrapping".into(),
        },
        usage(30),
        done_event(),
    ];
    let hooks = Scripted::new(vec![step1, step2]);
    let mut history = vec![Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::GuardStopped);
    assert_eq!(result.steps, 2);
    assert_eq!(result.usage.output_tokens, 110);
    let reminders = events_of(&result, "reminder_injected");
    assert_eq!(reminders.len(), 1);
    assert_eq!(reminders[0].payload["source"], "runaway");
    let stopped = events_of(&result, "guard_stopped");
    assert_eq!(stopped.len(), 1);
    assert_eq!(stopped[0].payload["guard"], "runaway");
}

fn assert_idle_guard_shape(guards: &GuardConfig) {
    assert_eq!(guards.max_output_tokens, 100);
    assert!(guards.text_loop_breaker);
    assert_eq!(MAX_OUTPUT_TOKENS, 32_000);
    // Content filter outcome remains terminal and unaffected by guards.
    let _ = StopReason::ContentFilter;
    let _ = Block::Text {
        text: String::new(),
    };
}
