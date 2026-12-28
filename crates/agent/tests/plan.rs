//! Plan-mode tests: write guard, plan file allowance, ExitPlanMode approval
//! and permission rules.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use omnicode_agent::{
    AgentConfig, AgentEvent, ApprovalOutcome, ApprovalPrompt, TurnHooks, TurnOutcome,
    permission_for, run_turn,
};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_tools::builtins::registry;

struct Scripted {
    steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
    approvals: std::sync::Mutex<Vec<ApprovalOutcome>>,
    asked: AtomicUsize,
    calls: AtomicUsize,
}

impl Scripted {
    fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            approvals: std::sync::Mutex::new(Vec::new()),
            asked: AtomicUsize::new(0),
            calls: AtomicUsize::new(0),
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
        self.calls.fetch_add(1, Ordering::SeqCst);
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

fn tool_step(id: &str, name: &str, args: serde_json::Value) -> Vec<StreamEvent> {
    vec![
        StreamEvent::ToolCall {
            id: id.into(),
            name: name.into(),
            args,
        },
        done(),
    ]
}

fn text_step(text: &str) -> Vec<StreamEvent> {
    vec![StreamEvent::TextDelta { text: text.into() }, done()]
}

fn results(result: &omnicode_agent::TurnResult) -> Vec<&AgentEvent> {
    result
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect()
}

#[tokio::test]
async fn plan_mode_blocks_workspace_writes_but_allows_the_plan_file() {
    let dir = tempfile::tempdir().unwrap();
    let plan_file = dir.path().join("plans").join("plan.md");
    std::fs::create_dir_all(plan_file.parent().unwrap()).unwrap();
    let other = dir.path().join("other.txt");
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.plan_mode = true;
    cfg.plan_file = Some(plan_file.clone());
    let hooks = Scripted::new(vec![
        tool_step(
            "c1",
            "Write",
            serde_json::json!({"path": other, "content": "nope"}),
        ),
        tool_step(
            "c2",
            "Write",
            serde_json::json!({"path": plan_file, "content": "# Plan\n\n1. Do it"}),
        ),
        text_step("done"),
    ]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("plan this")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry.clone(), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let tool_results = results(&result);
    assert_eq!(tool_results.len(), 2, "{:?}", result.events);
    assert_eq!(tool_results[0].payload["is_error"], true);
    assert!(
        tool_results[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("You may only write to the current plan file:"),
        "{}",
        tool_results[0].payload["output"]
    );
    assert!(!other.exists(), "other workspace file must not be written");
    assert_eq!(tool_results[1].payload["is_error"], false);
    assert_eq!(
        std::fs::read_to_string(&plan_file).unwrap(),
        "# Plan\n\n1. Do it"
    );
    let _ = cfg;
}

#[tokio::test]
async fn exit_plan_mode_auto_approves_in_yolo_and_ends_the_turn() {
    let dir = tempfile::tempdir().unwrap();
    let plan_file = dir.path().join("plan.md");
    std::fs::write(&plan_file, "# Plan\n\n1. Ship").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.plan_mode = true;
    cfg.plan_file = Some(plan_file.clone());
    let hooks = Scripted::new(vec![tool_step("c1", "ExitPlanMode", serde_json::json!({}))]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("plan and exit")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry.clone(), &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::StoppedByTool);
    assert_eq!(
        hooks.asked.load(Ordering::SeqCst),
        0,
        "Never Ask auto-approves ExitPlanMode"
    );
    let out = results(&result)[0].payload["output"].as_str().unwrap();
    assert!(out.contains("Plan mode deactivated"), "{out}");
    assert!(
        out.contains("## Approved Plan:\n# Plan\n\n1. Ship"),
        "{out}"
    );
}

#[tokio::test]
async fn exit_plan_mode_asks_for_approval_in_auto_and_manual() {
    for mode in ["auto", "manual"] {
        let dir = tempfile::tempdir().unwrap();
        let plan_file = dir.path().join("plan.md");
        std::fs::write(&plan_file, "# Plan\n").unwrap();
        let mut cfg = AgentConfig::new(dir.path(), "test-model");
        cfg.permission_mode = mode.into();
        cfg.plan_mode = true;
        cfg.plan_file = Some(plan_file);
        let hooks = Scripted::with_approvals(
            vec![tool_step("c1", "ExitPlanMode", serde_json::json!({}))],
            vec![ApprovalOutcome::Deny],
        );
        let registry = Arc::new(registry());
        let mut history = vec![omnicode_providers::Message::user("plan")];
        let mut emits = Vec::new();
        let result = run_turn(&cfg, registry.clone(), &hooks, &mut history, &mut emits).await;
        assert_eq!(hooks.asked.load(Ordering::SeqCst), 1, "mode {mode}");
        assert_eq!(results(&result)[0].payload["is_error"], true);
    }
}

#[tokio::test]
async fn exit_plan_mode_errors_outside_plan_mode_or_without_a_plan_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let hooks = Scripted::new(vec![
        tool_step("c1", "ExitPlanMode", serde_json::json!({})),
        text_step("ok"),
    ]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("exit")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry.clone(), &hooks, &mut history, &mut emits).await;
    let out = results(&result)[0].payload["output"].as_str().unwrap();
    assert!(
        out.contains("only be called while plan mode is active"),
        "{out}"
    );

    // Plan mode active but the plan file is missing: explicit error.
    let dir2 = tempfile::tempdir().unwrap();
    let missing = dir2.path().join("missing.md");
    let mut cfg2 = AgentConfig::new(dir2.path(), "test-model");
    cfg2.permission_mode = "yolo".into();
    cfg2.plan_mode = true;
    cfg2.plan_file = Some(missing.clone());
    let hooks2 = Scripted::new(vec![tool_step("c2", "ExitPlanMode", serde_json::json!({}))]);
    let mut history2 = vec![omnicode_providers::Message::user("exit")];
    let mut emits2 = Vec::new();
    let result2 = run_turn(&cfg2, registry.clone(), &hooks2, &mut history2, &mut emits2).await;
    let out2 = results(&result2)[0].payload["output"].as_str().unwrap();
    assert!(out2.contains("Write your plan to"), "{out2}");
}

#[test]
fn exit_plan_mode_permission_is_ask_unless_never_ask() {
    let registry = registry();
    let meta = &registry.resolve("ExitPlanMode").unwrap().meta;
    assert_eq!(
        permission_for("manual", meta),
        omnicode_agent::Permission::Ask
    );
    assert_eq!(
        permission_for("auto", meta),
        omnicode_agent::Permission::Ask
    );
    assert_eq!(
        permission_for("yolo", meta),
        omnicode_agent::Permission::Allow
    );
}
