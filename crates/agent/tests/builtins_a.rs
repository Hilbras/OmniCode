//! Builtins A agent wiring (spec 0021e): plan-mode tool blocking, notify/record
//! durable events and worktree mutation approvals.

#[allow(dead_code)]
mod common;

use std::sync::Arc;

use async_trait::async_trait;
use common::{Scripted, done_event};
use omnicode_agent::{AgentConfig, ApprovalOutcome, TurnOutcome, run_turn};
use omnicode_providers::StreamEvent;
use omnicode_tools::builtins;
use omnicode_tools::contract::{Tool, ToolContext, ToolMeta, ToolResult};
use serde_json::{Value, json};

struct StubTool {
    meta: ToolMeta,
}

#[async_trait]
impl Tool for StubTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }
    async fn execute(&self, _args: Value, _ctx: &ToolContext) -> ToolResult {
        ToolResult::ok("ran")
    }
}

fn stub(name: &str) -> Arc<StubTool> {
    let mut meta = ToolMeta::new(name, "stub", json!({"type": "object"}));
    meta.side_effect = omnicode_tools::SideEffect::Session;
    Arc::new(StubTool { meta })
}

fn tool_call(id: &str, name: &str, args: Value) -> StreamEvent {
    StreamEvent::ToolCall {
        id: id.into(),
        name: name.into(),
        args,
    }
}

fn text_step(text: &str) -> Vec<StreamEvent> {
    vec![StreamEvent::TextDelta { text: text.into() }, done_event()]
}

#[tokio::test]
async fn plan_mode_blocks_task_stop_and_cron_delete_but_siblings_run() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    std::fs::write(&file, "hello").unwrap();
    let plan_file = dir.path().join("plan.md");
    std::fs::write(&plan_file, "# plan\n").unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.plan_mode = true;
    cfg.plan_file = Some(plan_file);
    let hooks = Scripted::new(vec![
        vec![
            tool_call("t1", "TaskStop", json!({"id": "task-1"})),
            tool_call("c1", "CronDelete", json!({"id": "job-1"})),
            tool_call("r1", "Read", json!({"path": "note.txt"})),
            done_event(),
        ],
        text_step("done"),
    ]);
    let mut reg = builtins::registry();
    reg.register(stub("TaskStop"));
    reg.register(stub("CronDelete"));
    let registry = Arc::new(reg);
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let results: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(results.len(), 3, "{:?}", result.events);
    for id in ["t1", "c1"] {
        let event = results.iter().find(|e| e.payload["call_id"] == id).unwrap();
        assert_eq!(event.payload["is_error"], true, "{}", event.payload);
        assert!(
            event.payload["output"]
                .as_str()
                .unwrap()
                .contains("blocked while plan mode is active"),
            "{}",
            event.payload
        );
    }
    let read = results
        .iter()
        .find(|e| e.payload["call_id"] == "r1")
        .unwrap();
    assert_eq!(read.payload["is_error"], false, "{}", read.payload);
}

#[tokio::test]
async fn notify_and_record_notes_emit_durable_events_and_write_files() {
    let dir = tempfile::tempdir().unwrap();
    let session_dir = dir.path().join("session");
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.notify_user = true;
    cfg.session_dir = Some(session_dir.clone());
    let hooks = Scripted::new(vec![
        vec![
            tool_call(
                "n1",
                "NotifyUser",
                json!({"message": "**Progress** update"}),
            ),
            tool_call(
                "a1",
                "ArtifactRecord",
                json!({"name": "summary.md", "content": "# Summary\nDone"}),
            ),
            done_event(),
        ],
        text_step("done"),
    ]);
    let registry = Arc::new(builtins::registry());
    let mut history = vec![omnicode_providers::Message::user("go")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let notify = result
        .events
        .iter()
        .find(|e| e.kind == "notify_user")
        .expect("notify_user event");
    assert_eq!(notify.payload["message"], "**Progress** update");
    let record = result
        .events
        .iter()
        .find(|e| e.kind == "record_saved")
        .expect("record_saved event");
    assert_eq!(record.payload["record"]["kind"], "artifact");
    assert_eq!(record.payload["record"]["name"], "summary.md");
    let results: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].payload["output"], "Update shown to the user.");
    assert!(
        results[1].payload["output"]
            .as_str()
            .unwrap()
            .contains("artifacts/artifact-")
    );
    let artifacts = session_dir.join("artifacts");
    assert!(artifacts.is_dir(), "record dir created");
    let count = std::fs::read_dir(&artifacts).unwrap().count();
    assert_eq!(count, 1);
}

fn git(dir: &std::path::Path, args: &[&str]) {
    let status = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .env("GIT_AUTHOR_NAME", "Omni")
        .env("GIT_AUTHOR_EMAIL", "omni@example.com")
        .env("GIT_COMMITTER_NAME", "Omni")
        .env("GIT_COMMITTER_EMAIL", "omni@example.com")
        .stdin(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "git {args:?} failed");
}

#[tokio::test]
async fn worktree_mutations_require_approval() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    std::fs::write(repo.join("a.txt"), "hi\n").unwrap();
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-qm", "init"]);
    std::fs::create_dir_all(repo.join(".worktrees")).unwrap();
    let target = repo.join(".worktrees/feature");
    let mut cfg = AgentConfig::new(&repo, "test-model");
    cfg.permission_mode = "auto".into();
    let hooks = Scripted::with_approvals(
        vec![
            vec![
                tool_call(
                    "w1",
                    "WorktreeCreate",
                    json!({"branch": "feature", "path": target.display().to_string()}),
                ),
                done_event(),
            ],
            text_step("denied"),
        ],
        vec![ApprovalOutcome::Deny],
    );
    let registry = Arc::new(builtins::registry());
    let mut history = vec![omnicode_providers::Message::user("create worktree")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let asked: Vec<_> = result
        .events
        .iter()
        .filter(|e| e.kind == "approval_requested")
        .collect();
    assert_eq!(asked.len(), 1, "{:?}", result.events);
    assert_eq!(asked[0].payload["tool_name"], "WorktreeCreate");
    assert!(!target.exists(), "denied worktree create must not run");
}

#[test]
fn plan_mode_blocks_cron_and_automation_mutations() {
    use omnicode_agent::plan::blocks_plan_tool;
    for name in [
        "TaskStop",
        "CronCreate",
        "CronDelete",
        "AutomationCreate",
        "AutomationPause",
        "AutomationResume",
        "AutomationDelete",
    ] {
        assert!(
            blocks_plan_tool(name),
            "{name} should be blocked in plan mode"
        );
    }
    for name in ["CronList", "AutomationList", "Read", "TaskList"] {
        assert!(
            !blocks_plan_tool(name),
            "{name} should stay allowed in plan mode"
        );
    }
}
