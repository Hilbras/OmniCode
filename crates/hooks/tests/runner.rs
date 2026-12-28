//! Hook runner semantics matrix (spec 0024a): exit codes, stdout JSON,
//! stdin payload, cwd/env, timeout and fail-open behavior.

use std::path::Path;

use omnicode_hooks::{HookAction, HookDef, HookEvent, HookResult, run_hook};
use serde_json::json;

fn def(event: HookEvent, command: &str) -> HookDef {
    HookDef::new(event, command).with_timeout(5)
}

async fn run(def: &HookDef, input: &serde_json::Value) -> HookResult {
    run_hook(def, input, Path::new("/tmp"), false).await
}

#[tokio::test]
async fn exit_codes_allow_block_and_fail_open() {
    let ok = run(&def(HookEvent::PreToolUse, "printf 'ok\\n'"), &json!({})).await;
    assert_eq!(ok.action, HookAction::Allow);
    assert_eq!(ok.exit_code, Some(0));
    assert_eq!(ok.stdout.trim(), "ok");

    let block = run(
        &def(HookEvent::PreToolUse, "printf 'blocked\\n' >&2; exit 2"),
        &json!({}),
    )
    .await;
    assert_eq!(block.action, HookAction::Block);
    assert_eq!(block.reason.as_deref(), Some("blocked"));

    let default_block = run(&def(HookEvent::PreToolUse, "exit 2"), &json!({})).await;
    assert_eq!(default_block.action, HookAction::Block);
    assert_eq!(default_block.reason, None);

    let other = run(&def(HookEvent::PreToolUse, "exit 3"), &json!({})).await;
    assert_eq!(other.action, HookAction::Allow);
    assert_eq!(other.exit_code, Some(3));

    let crash = run(&def(HookEvent::PreToolUse, "kill -9 $$"), &json!({})).await;
    assert_eq!(crash.action, HookAction::Allow);
    assert_eq!(crash.exit_code, None);
    assert!(crash.errored);
}

#[tokio::test]
async fn stdout_json_permission_decisions() {
    let deny = run(
        &def(
            HookEvent::PreToolUse,
            r#"printf '{"hookSpecificOutput":{"permissionDecision":"deny","permissionDecisionReason":"use rg"}}'"#,
        ),
        &json!({}),
    )
    .await;
    assert_eq!(deny.action, HookAction::Block);
    assert_eq!(deny.reason.as_deref(), Some("use rg"));
    assert!(deny.structured_output);

    let approve = run(
        &def(
            HookEvent::PreToolUse,
            r#"printf '{"hookSpecificOutput":{"permissionDecision":"approve","permissionDecisionReason":"org policy"}}'"#,
        ),
        &json!({}),
    )
    .await;
    assert_eq!(approve.action, HookAction::Approve);
    assert_eq!(approve.reason.as_deref(), Some("org policy"));
    assert!(approve.structured_output);

    let message = run(
        &def(
            HookEvent::UserPromptSubmit,
            r#"printf '{"message":"hook says hi"}'"#,
        ),
        &json!({}),
    )
    .await;
    assert_eq!(message.action, HookAction::Allow);
    assert_eq!(message.message.as_deref(), Some("hook says hi"));
    assert!(message.structured_output);

    // Empty JSON object is structured with no message; plain stdout is not.
    let empty = run(&def(HookEvent::Stop, r#"printf '{}'"#), &json!({})).await;
    assert_eq!(empty.action, HookAction::Allow);
    assert_eq!(empty.message, None);
    assert!(empty.structured_output);

    // JSON only counts on exit 0.
    let nonzero = run(
        &def(
            HookEvent::PreToolUse,
            r#"printf '{"hookSpecificOutput":{"permissionDecision":"deny"}}'; exit 1"#,
        ),
        &json!({}),
    )
    .await;
    assert_eq!(nonzero.action, HookAction::Allow);
    assert!(!nonzero.structured_output);
}

#[tokio::test]
async fn stdin_payload_cwd_env_and_isolated_environment() {
    let payload =
        json!({"hook_event_name": "PreToolUse", "tool_name": "Bash", "tool_call_id": "call_1"});
    let read = run(&def(HookEvent::PreToolUse, "cat"), &payload).await;
    assert_eq!(read.exit_code, Some(0));
    let parsed: serde_json::Value = serde_json::from_str(read.stdout.trim()).unwrap();
    assert_eq!(parsed["hook_event_name"], "PreToolUse");
    assert_eq!(parsed["tool_name"], "Bash");
    assert_eq!(parsed["tool_call_id"], "call_1");

    // Explicit env wins; ambient secrets are not inherited by default.
    let dir = tempfile::tempdir().unwrap();
    let env_def = HookDef::new(
        HookEvent::PreToolUse,
        "printf '%s|%s|%s' \"$OMNI_HOOK\" \"$OMNI_SECRET\" \"$(pwd)\"",
    )
    .with_timeout(5)
    .with_cwd(dir.path())
    .with_env("OMNI_HOOK", "from-env");
    let out = run_hook(&env_def, &json!({}), Path::new("/"), false).await;
    let parts: Vec<&str> = out.stdout.split('|').collect();
    assert_eq!(parts[0], "from-env");
    assert_eq!(parts[1], "");
    assert_eq!(
        std::fs::canonicalize(parts[2]).unwrap(),
        std::fs::canonicalize(dir.path()).unwrap()
    );
}

#[tokio::test]
async fn timeout_terminates_process_group_and_fails_open() {
    let slow = HookDef::new(HookEvent::PreToolUse, "sleep 30").with_timeout(1);
    let started = std::time::Instant::now();
    let result = run(&slow, &json!({})).await;
    assert!(result.timed_out);
    assert_eq!(result.action, HookAction::Allow);
    assert!(
        started.elapsed() < std::time::Duration::from_secs(5),
        "timeout took {:?}",
        started.elapsed()
    );

    // Missing cwd fails open with an error result (never blocks).
    let missing = HookDef::new(HookEvent::PreToolUse, "true")
        .with_timeout(5)
        .with_cwd("/nonexistent-hook-cwd-xyz");
    let err = run_hook(&missing, &json!({}), Path::new("/tmp"), false).await;
    assert_eq!(err.action, HookAction::Allow);
    assert!(err.errored);
}
