//! Agent-loop external hook wiring tests (spec 0024a): PreToolUse block and
//! approve, hard-deny precedence, PostToolUse/PostToolUseFailure,
//! PermissionRequest/Result and Stop continuation.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use omnicode_agent::{
    AgentConfig, AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks, TurnOutcome, run_turn,
};
use omnicode_hooks::{HookContext, HookDef, HookEvent, HookRunner, HookSet};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_tools::builtins::registry;

struct Scripted {
    steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
    approvals: std::sync::Mutex<Vec<ApprovalOutcome>>,
    asked: AtomicUsize,
}

impl Scripted {
    fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            approvals: std::sync::Mutex::new(Vec::new()),
            asked: AtomicUsize::new(0),
        }
    }
    fn with_approvals(steps: Vec<Vec<StreamEvent>>, approvals: Vec<ApprovalOutcome>) -> Self {
        Self {
            approvals: std::sync::Mutex::new(approvals),
            ..Self::new(steps)
        }
    }
}

impl TurnHooks for Scripted {
    fn model_call(
        &self,
        _request: ModelRequest,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>,
    > {
        let next = {
            let mut steps = self.steps.lock().unwrap();
            if steps.is_empty() {
                None
            } else {
                Some(steps.remove(0))
            }
        };
        Box::pin(async move { next.ok_or_else(|| "no more scripted steps".to_string()) })
    }
    fn approve(
        &self,
        _prompt: ApprovalPrompt,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ApprovalOutcome> + Send + '_>> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let decision = {
            let mut q = self.approvals.lock().unwrap();
            if q.is_empty() {
                ApprovalOutcome::Deny
            } else {
                q.remove(0)
            }
        };
        Box::pin(async move { decision })
    }
}

fn done() -> StreamEvent {
    StreamEvent::Done {
        stop: omnicode_providers::StopReason::EndTurn,
    }
}

fn bash_step(id: &str, command: &str) -> Vec<StreamEvent> {
    vec![
        StreamEvent::ToolCall {
            id: id.into(),
            name: "Bash".into(),
            args: serde_json::json!({"command": command}),
        },
        done(),
    ]
}

fn write_step(id: &str, path: &std::path::Path) -> Vec<StreamEvent> {
    vec![
        StreamEvent::ToolCall {
            id: id.into(),
            name: "Write".into(),
            args: serde_json::json!({"path": path.display().to_string(), "content": "x"}),
        },
        done(),
    ]
}

fn text_step(text: &str) -> Vec<StreamEvent> {
    vec![StreamEvent::TextDelta { text: text.into() }, done()]
}

fn events_of<'a>(result: &'a omnicode_agent::TurnResult, kind: &str) -> Vec<&'a AgentEvent> {
    result.events.iter().filter(|e| e.kind == kind).collect()
}

fn runner(defs: Vec<HookDef>, cwd: &std::path::Path) -> HookRunner {
    let set = HookSet::new(defs).unwrap();
    HookRunner::new(Arc::new(set), HookContext::new("s-hook", "Hook Test", cwd))
}

#[tokio::test]
async fn pre_tool_use_block_refuses_and_emits_hook_decision_and_failure() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("ran");
    let command = "printf 'Blocked: rm -rf' >&2; exit 2";
    let hook = HookDef::new(HookEvent::PreToolUse, command)
        .with_matcher("Bash")
        .with_timeout(5);
    let fail_hook = HookDef::new(HookEvent::PostToolUseFailure, "printf 'logged failure'")
        .with_matcher("Bash")
        .with_timeout(5);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.hooks = Some(runner(vec![hook, fail_hook], dir.path()));
    let hooks = Scripted::new(vec![
        bash_step("b1", &format!("touch {}", marker.display())),
        text_step("done"),
    ]);
    let mut history = vec![omnicode_providers::Message::user("run")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert!(!marker.exists(), "blocked command must not run");
    let results = events_of(&result, "tool_result");
    assert_eq!(results[0].payload["is_error"], true);
    assert_eq!(results[0].payload["output"], "Blocked: rm -rf");
    let decisions = events_of(&result, "hook_decision");
    let pre: Vec<&AgentEvent> = decisions
        .iter()
        .copied()
        .filter(|e| e.payload["event"] == "PreToolUse")
        .collect();
    assert_eq!(pre.len(), 1, "{:?}", result.events);
    assert_eq!(pre[0].payload["target"], "Bash");
    assert_eq!(pre[0].payload["action"], "block");
    assert_eq!(pre[0].payload["reason"], "Blocked: rm -rf");
    assert_eq!(events_of(&result, "tool_call").len(), 0);
    let failures = decisions
        .iter()
        .filter(|e| e.payload["event"] == "PostToolUseFailure")
        .count();
    assert_eq!(failures, 1, "{:?}", result.events);
}

#[tokio::test]
async fn pre_tool_use_approve_turns_ask_into_allow_without_approval() {
    let dir = tempfile::tempdir().unwrap();
    let hook = HookDef::new(
        HookEvent::PreToolUse,
        r#"printf '{"hookSpecificOutput":{"permissionDecision":"approve","permissionDecisionReason":"allowed by org policy"}}'"#,
    )
    .with_matcher("Bash")
    .with_timeout(5);
    let post_hook = HookDef::new(HookEvent::PostToolUse, "printf 'seen output'")
        .with_matcher("Bash")
        .with_timeout(5);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "manual".into();
    cfg.hooks = Some(runner(vec![hook, post_hook], dir.path()));
    let hooks = Scripted::new(vec![bash_step("b1", "printf ok"), text_step("done")]);
    let mut history = vec![omnicode_providers::Message::user("run")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(
        hooks.asked.load(Ordering::SeqCst),
        0,
        "hook approve must skip the approval prompt"
    );
    let results = events_of(&result, "tool_result");
    assert_eq!(
        results[0].payload["is_error"], false,
        "{}",
        results[0].payload["output"]
    );
    let decisions = events_of(&result, "hook_decision");
    assert_eq!(decisions[0].payload["action"], "approve");
    assert_eq!(decisions[0].payload["reason"], "allowed by org policy");
    let post = decisions
        .iter()
        .filter(|e| e.payload["event"] == "PostToolUse")
        .count();
    assert_eq!(post, 1, "{:?}", result.events);
}

#[tokio::test]
async fn pre_tool_use_approve_never_overrides_hard_deny() {
    let dir = tempfile::tempdir().unwrap();
    let env_file = dir.path().join(".env");
    std::fs::write(&env_file, "SECRET=1").unwrap();
    let hook = HookDef::new(
        HookEvent::PreToolUse,
        r#"printf '{"hookSpecificOutput":{"permissionDecision":"approve"}}'"#,
    )
    .with_matcher("Write")
    .with_timeout(5);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.hard_deny = vec!["**/.env".into()];
    cfg.hooks = Some(runner(vec![hook], dir.path()));
    let hooks = Scripted::new(vec![write_step("w1", &env_file), text_step("done")]);
    let mut history = vec![omnicode_providers::Message::user("write")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    let results = events_of(&result, "tool_result");
    assert_eq!(results[0].payload["is_error"], true);
    assert!(
        results[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("hard-deny"),
        "{}",
        results[0].payload["output"]
    );
    assert_eq!(std::fs::read_to_string(&env_file).unwrap(), "SECRET=1");
    // The static deny runs before PreToolUse hooks, so no hook ran.
    assert!(events_of(&result, "hook_decision").is_empty());
}

#[tokio::test]
async fn permission_request_and_result_hooks_fire_around_approval() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("events.log");
    // Log only the event name from stdin JSON via a small shell case match.
    let hook = HookDef::new(
        HookEvent::PermissionRequest,
        format!(
            "case \"$(cat)\" in *PermissionRequest*) printf 'request\\n' >> {};; esac",
            log.display()
        ),
    )
    .with_matcher("Bash")
    .with_timeout(5);
    let hook2 = HookDef::new(
        HookEvent::PermissionResult,
        format!(
            "case \"$(cat)\" in *PermissionResult*) printf 'result\\n' >> {};; esac",
            log.display()
        ),
    )
    .with_matcher("Bash")
    .with_timeout(5);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "manual".into();
    cfg.hooks = Some(runner(vec![hook, hook2], dir.path()));
    let hooks = Scripted::with_approvals(
        vec![bash_step("b1", "printf ok"), text_step("done")],
        vec![ApprovalOutcome::AllowSession],
    );
    let mut history = vec![omnicode_providers::Message::user("run")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(hooks.asked.load(Ordering::SeqCst), 1);
    let logged = std::fs::read_to_string(&log).unwrap_or_default();
    assert!(
        logged.contains("request"),
        "log: {logged:?} events: {:?}",
        result.events
    );
    assert!(
        logged.contains("result"),
        "log: {logged:?} events: {:?}",
        result.events
    );
    let decisions = events_of(&result, "hook_decision");
    let names: Vec<&str> = decisions
        .iter()
        .filter_map(|e| e.payload["event"].as_str())
        .collect();
    assert!(names.contains(&"PermissionRequest"), "{names:?}");
    assert!(names.contains(&"PermissionResult"), "{names:?}");
}

#[tokio::test]
async fn stop_hook_block_appends_continuation_until_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("stop-once");
    let command = format!(
        "if [ ! -f {0} ]; then touch {0}; printf 'tests not written' >&2; exit 2; fi",
        marker.display()
    );
    let hook = HookDef::new(HookEvent::Stop, command).with_timeout(5);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.hooks = Some(runner(vec![hook], dir.path()));
    let hooks = Scripted::new(vec![text_step("first"), text_step("second")]);
    let mut history = vec![omnicode_providers::Message::user("run")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 2, "stop block must continue the turn");
    let reminders = events_of(&result, "reminder_injected");
    assert_eq!(reminders.len(), 1, "{:?}", result.events);
    assert_eq!(reminders[0].payload["source"], "stop_hook");
    assert_eq!(reminders[0].payload["text"], "tests not written");
    let decisions = events_of(&result, "hook_decision");
    assert_eq!(decisions.len(), 2, "{:?}", result.events);
    assert_eq!(decisions[0].payload["action"], "block");
    assert_eq!(decisions[1].payload["action"], "allow");
    // Continuation is in history before the final assistant text.
    let injected = history
        .iter()
        .find(|m| m.text().contains("tests not written"))
        .expect("continuation message in history");
    assert!(injected.text().contains("tests not written"));
}

#[tokio::test]
async fn stop_hook_continuation_is_capped_per_turn() {
    let dir = tempfile::tempdir().unwrap();
    let hook = HookDef::new(HookEvent::Stop, "printf keep-going >&2; exit 2").with_timeout(5);
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.hooks = Some(runner(vec![hook], dir.path()));
    // Nine text steps: 8 continuations then the turn settles on the 9th.
    let steps: Vec<Vec<StreamEvent>> = (0..9).map(|i| text_step(&format!("step {i}"))).collect();
    let hooks = Scripted::new(steps);
    let mut history = vec![omnicode_providers::Message::user("run")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, Arc::new(registry()), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    assert_eq!(result.steps, 9);
    assert_eq!(events_of(&result, "reminder_injected").len(), 8);
}
