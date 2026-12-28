//! Hook selection, block-wins resolution, dedupe, parallel execution and
//! config-driven triggering (spec 0024a).

use std::path::Path;

use omnicode_config::Config;
use omnicode_hooks::{
    HookAction, HookContext, HookDecision, HookDef, HookEvent, HookSet, decision_payload,
    defs_from_section, hook_set_from_config, prompt_block_reason, rendered_context,
    resolve_decision, select_hooks,
};
use serde_json::json;

#[tokio::test]
async fn matcher_regex_selects_and_identical_commands_run_once() {
    let defs = vec![
        HookDef::new(HookEvent::PreToolUse, "printf one").with_matcher("Bash|Write"),
        HookDef::new(HookEvent::PreToolUse, "printf one").with_matcher("Bash"),
        HookDef::new(HookEvent::PreToolUse, "printf two").with_matcher("Read"),
        HookDef::new(HookEvent::Stop, "printf stop"),
    ];
    let selected = select_hooks(&defs, HookEvent::PreToolUse, "Bash");
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].command, "printf one");

    let set = HookSet::new(defs).unwrap();
    let ctx = HookContext::new("s-1", "Title", "/tmp");
    let outcome = set
        .trigger(HookEvent::PreToolUse, &ctx, "Bash", &json!({}))
        .await;
    assert_eq!(outcome.matched, 1);
    assert_eq!(outcome.results.len(), 1);
    assert_eq!(outcome.results[0].stdout.trim(), "one");
    assert!(outcome.decision.is_none());

    let none = set
        .trigger(HookEvent::PreToolUse, &ctx, "Grep", &json!({}))
        .await;
    assert!(none.is_empty());

    let summary = set.summary();
    assert_eq!(summary.get("PreToolUse"), Some(&3));
    assert_eq!(summary.get("Stop"), Some(&1));
}

#[tokio::test]
async fn block_wins_over_approve_and_hooks_run_in_parallel() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("marker");
    // First hook approves; second blocks after a short sleep (parallel means
    // both run, and block still wins).
    let approve = HookDef::new(
        HookEvent::PreToolUse,
        r#"printf '{"hookSpecificOutput":{"permissionDecision":"approve","permissionDecisionReason":"org"}}'"#,
    )
    .with_matcher("Bash")
    .with_timeout(5);
    let block = HookDef::new(
        HookEvent::PreToolUse,
        format!(
            "sleep 0.2; touch {}; printf blocked >&2; exit 2",
            marker.display()
        ),
    )
    .with_matcher("Bash")
    .with_timeout(5);
    let set = HookSet::new(vec![approve, block]).unwrap();
    let ctx = HookContext::new("s-1", "Title", "/tmp");
    let started = std::time::Instant::now();
    let outcome = set
        .trigger(HookEvent::PreToolUse, &ctx, "Bash", &json!({}))
        .await;
    assert_eq!(outcome.matched, 2);
    assert!(marker.exists(), "block hook should have run");
    assert!(
        started.elapsed() < std::time::Duration::from_secs(1),
        "hooks should run in parallel, took {:?}",
        started.elapsed()
    );
    assert_eq!(
        outcome.decision,
        Some(HookDecision::Block {
            reason: "blocked".into()
        })
    );
    assert_eq!(outcome.decision_kind(), "block");
    let payload = decision_payload(HookEvent::PreToolUse, "Bash", &outcome);
    assert_eq!(payload["event"], "PreToolUse");
    assert_eq!(payload["target"], "Bash");
    assert_eq!(payload["action"], "block");
    assert_eq!(payload["reason"], "blocked");
    assert_eq!(payload["matched"], 2);
    assert_eq!(payload["failed"], 0);
}

#[tokio::test]
async fn approve_resolution_and_prompt_render() {
    let approve = HookDef::new(
        HookEvent::PreToolUse,
        r#"printf '{"hookSpecificOutput":{"permissionDecision":"approve","permissionDecisionReason":"allowed by org policy"}}'"#,
    );
    let set = HookSet::new(vec![approve]).unwrap();
    let ctx = HookContext::new("s-1", "Title", "/tmp");
    let outcome = set
        .trigger(HookEvent::PreToolUse, &ctx, "Bash", &json!({}))
        .await;
    assert_eq!(
        outcome.decision,
        Some(HookDecision::Approve {
            reason: Some("allowed by org policy".into())
        })
    );
    assert_eq!(outcome.decision_kind(), "approve");
    assert_eq!(outcome.block_reason(), None);

    let allow = HookDef::new(HookEvent::UserPromptSubmit, "printf 'context note'");
    let set = HookSet::new(vec![allow]).unwrap();
    let outcome = set
        .trigger(HookEvent::UserPromptSubmit, &ctx, "hello", &json!({}))
        .await;
    assert!(outcome.decision.is_none());
    let rendered = rendered_context(HookEvent::UserPromptSubmit, &outcome.results);
    assert_eq!(
        rendered,
        vec!["<hook_result hook_event=\"UserPromptSubmit\">\ncontext note\n</hook_result>"]
    );
    assert_eq!(prompt_block_reason(&outcome.results), None);

    // A blocked prompt with no message uses the pinned default reason.
    let block = HookDef::new(HookEvent::UserPromptSubmit, "exit 2");
    let set = HookSet::new(vec![block]).unwrap();
    let outcome = set
        .trigger(HookEvent::UserPromptSubmit, &ctx, "hello", &json!({}))
        .await;
    assert_eq!(
        prompt_block_reason(&outcome.results).as_deref(),
        Some("Blocked by UserPromptSubmit hook")
    );
    assert!(rendered_context(HookEvent::UserPromptSubmit, &outcome.results).is_empty());
}

#[tokio::test]
async fn config_section_drives_hook_set_and_payload_base() {
    let config: Config = omnicode_config::parse_toml(
        r#"
[[hooks]]
event = "PreToolUse"
matcher = "Bash"
command = "cat"
timeout = 5
"#,
    )
    .unwrap();
    assert_eq!(config.hooks.len(), 1);
    let defs = defs_from_section(&config.hooks).unwrap();
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].event, HookEvent::PreToolUse);
    let set = hook_set_from_config(&config).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let ctx = HookContext::new("sess-9", "Fix the login page", dir.path());
    let outcome = set
        .trigger(
            HookEvent::PreToolUse,
            &ctx,
            "Bash",
            &json!({"tool_name": "Bash", "tool_input": {"command": "ls"}}),
        )
        .await;
    assert_eq!(outcome.results.len(), 1);
    let parsed: serde_json::Value = serde_json::from_str(outcome.results[0].stdout.trim()).unwrap();
    assert_eq!(parsed["hook_event_name"], "PreToolUse");
    assert_eq!(parsed["session_id"], "sess-9");
    assert_eq!(parsed["session_title"], "Fix the login page");
    assert_eq!(parsed["client_type"], "omnicode_code_cli");
    assert_eq!(parsed["cwd"], dir.path().display().to_string());
    assert_eq!(parsed["tool_name"], "Bash");
    assert_eq!(parsed["tool_input"]["command"], "ls");
}

#[test]
fn failed_and_timed_out_results_are_counted_in_decision_payload() {
    use omnicode_hooks::{HookOutcome, result_failed};
    let outcome = HookOutcome {
        matched: 3,
        results: vec![
            omnicode_hooks::HookResult {
                action: HookAction::Allow,
                exit_code: Some(1),
                ..Default::default()
            },
            omnicode_hooks::HookResult {
                action: HookAction::Allow,
                timed_out: true,
                ..Default::default()
            },
            omnicode_hooks::HookResult {
                action: HookAction::Allow,
                exit_code: Some(2),
                ..Default::default()
            },
        ],
        decision: None,
    };
    assert_eq!(
        outcome.results.iter().filter(|r| result_failed(r)).count(),
        2
    );
    let payload = decision_payload(HookEvent::Stop, "", &outcome);
    assert_eq!(payload["failed"], 2);
    assert_eq!(payload["action"], "allow");
    let _ = Path::new("/tmp");
    assert_eq!(resolve_decision(HookEvent::Stop, &[]), None);
}
