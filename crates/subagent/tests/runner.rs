//! Subagent runner core tests (spec 0019b): isolation, allowlists, background
//! task draining and failure events.

mod common;

use std::time::Duration;

use common::*;
use omnicode_subagent::SubagentRunner;
use omnicode_tools::SubagentRequest;
use serde_json::json;

#[test]
fn isolation_own_wire_log_and_events() {
    let h = harness();
    let model = ScriptedModel::new(vec![text("child final handoff")]);
    let runner = SubagentRunner::new(settings(&h, model.clone()));
    let outcome = block_on(runner.spawn(SubagentRequest {
        prompt: "SECRET_CHILD_TASK".into(),
        description: "isolated child task".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(outcome.agent_id, "agent-1");
    assert_eq!(outcome.subagent_type, "coder");
    assert_eq!(outcome.status, "completed");
    assert_eq!(outcome.result, "child final handoff");
    assert_eq!(outcome.provider, "primary-provider");
    assert_eq!(outcome.model, "primary-model");

    let calls = model.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].messages.len(), 1, "child sees only its prompt");
    let prompt_text = serde_json::to_string(&calls[0].messages[0]).unwrap();
    assert!(prompt_text.contains("SECRET_CHILD_TASK"));
    assert!(
        calls[0]
            .system
            .as_deref()
            .unwrap_or("")
            .contains("coding subagent")
    );

    let child_kinds = event_kinds(&h.store, &h.session_id, "agent-1");
    assert!(child_kinds.contains(&"prompt_submitted".to_string()));
    assert!(child_kinds.contains(&"assistant_message".to_string()));
    let parent_kinds = event_kinds(&h.store, &h.session_id, "main");
    assert_eq!(
        parent_kinds
            .iter()
            .filter(|k| *k == "agent_spawned")
            .count(),
        1
    );
    assert_eq!(
        parent_kinds
            .iter()
            .filter(|k| *k == "agent_completed")
            .count(),
        1
    );
    assert!(!parent_kinds.contains(&"assistant_message".to_string()));
    let parent_text = serde_json::to_string(
        &h.store
            .lock()
            .unwrap()
            .records(&h.session_id, "main")
            .unwrap()
            .iter()
            .map(|r| &r.payload)
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert!(!parent_text.contains("SECRET_CHILD_TASK"));
    // Second spawn gets the next id.
    let model2 = ScriptedModel::new(vec![text("second")]);
    let runner2 = SubagentRunner::new(settings(&h, model2));
    let second = block_on(runner2.spawn(SubagentRequest {
        prompt: "second task".into(),
        description: "second child task".into(),
        subagent_type: Some("explore".into()),
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(second.agent_id, "agent-2");
}

#[test]
fn allowlist_visible_tools_and_pre_execution_refusal() {
    let h = harness();
    let model = ScriptedModel::new(vec![
        tool_call("c1", "Write", json!({"path": "x.txt", "content": "nope"})),
        text("done after refusal"),
    ]);
    let runner = SubagentRunner::new(settings(&h, model.clone()));
    let outcome = block_on(runner.spawn(SubagentRequest {
        prompt: "try to write".into(),
        description: "explore allowlist check".into(),
        subagent_type: Some("explore".into()),
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(outcome.status, "completed");
    let calls = model.calls();
    assert_eq!(calls.len(), 2);
    let visible: Vec<&str> = calls[0].tools.iter().map(|t| t.name.as_str()).collect();
    assert!(visible.contains(&"Read"));
    assert!(visible.contains(&"Grep"));
    assert!(!visible.contains(&"Write"));
    assert!(!visible.contains(&"Edit"));
    assert!(!visible.contains(&"Agent"));
    let second = serde_json::to_string(&calls[1].messages).unwrap();
    assert!(
        second.contains("tool 'Write' is not allowed for this agent"),
        "{second}"
    );
    let child_records = h
        .store
        .lock()
        .unwrap()
        .records(&h.session_id, "agent-1")
        .unwrap();
    assert!(child_records.iter().any(|r| {
        r.kind == "tool_result" && r.payload.get("is_error").and_then(|v| v.as_bool()) == Some(true)
    }));
}

#[test]
fn completion_waits_for_child_background_tasks() {
    let h = harness();
    let model = ScriptedModel::new(vec![
        tool_call(
            "c1",
            "Bash",
            json!({"command": "sleep 0.15; echo bg-done", "run_in_background": true, "description": "short background job"}),
        ),
        text("all done"),
    ]);
    let mut s = settings(&h, model);
    s.permission_mode = "yolo".into();
    let runner = SubagentRunner::new(s);
    let started = std::time::Instant::now();
    let outcome = block_on(runner.spawn(SubagentRequest {
        prompt: "run background job".into(),
        description: "wait background task".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(outcome.status, "completed");
    assert!(
        started.elapsed() >= Duration::from_millis(140),
        "runner returned before child background task finished: {:?}",
        started.elapsed()
    );
}

#[test]
fn model_failure_emits_failed_event() {
    let h = harness();
    let model = ScriptedModel::new(vec![Err("boom".into())]);
    let runner = SubagentRunner::new(settings(&h, model));
    let err = block_on(runner.spawn(SubagentRequest {
        prompt: "fail".into(),
        description: "failing child task".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap_err();
    assert!(!err.is_empty());
    let records = h
        .store
        .lock()
        .unwrap()
        .records(&h.session_id, "main")
        .unwrap();
    assert!(records.iter().any(|r| r.kind == "agent_failed"));
    assert!(!records.iter().any(|r| r.kind == "agent_completed"));
}
