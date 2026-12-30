//! Shell policy chain tests: dangerous-command guard (asks in every mode,
//! including yolo), exec-policy verdict/prompt passes, session approval
//! interplay, hosts amendment.

use std::sync::Arc;

use omnicode_agent::{
    AgentConfig, AgentEvent, ApprovalOutcome, ApprovalPrompt, ShellPolicy, TurnHooks, TurnOutcome,
    run_turn,
};
use omnicode_providers::{ModelRequest, StreamEvent};
use omnicode_shell_policy::{ExecPolicy, load_exec_policy};
use omnicode_tools::builtins::registry;

struct Scripted {
    steps: std::sync::Mutex<Vec<Vec<StreamEvent>>>,
    approvals: std::sync::Mutex<Vec<ApprovalOutcome>>,
    asked: std::sync::Mutex<Vec<ApprovalPrompt>>,
}

impl Scripted {
    fn new(steps: Vec<Vec<StreamEvent>>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            approvals: std::sync::Mutex::new(Vec::new()),
            asked: std::sync::Mutex::new(Vec::new()),
        }
    }
    fn with_approvals(steps: Vec<Vec<StreamEvent>>, approvals: Vec<ApprovalOutcome>) -> Self {
        Self {
            steps: std::sync::Mutex::new(steps),
            approvals: std::sync::Mutex::new(approvals),
            asked: std::sync::Mutex::new(Vec::new()),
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
        prompt: ApprovalPrompt,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = ApprovalOutcome> + Send + '_>> {
        self.asked.lock().unwrap().push(prompt);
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

fn done_event() -> StreamEvent {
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
        done_event(),
    ]
}

fn final_step() -> Vec<StreamEvent> {
    vec![
        StreamEvent::TextDelta {
            text: "done".into(),
        },
        done_event(),
    ]
}

fn events_of<'a>(result: &'a omnicode_agent::TurnResult, kind: &str) -> Vec<&'a AgentEvent> {
    result.events.iter().filter(|e| e.kind == kind).collect()
}

fn policy(exec: Option<ExecPolicy>) -> ShellPolicy {
    ShellPolicy {
        exec,
        dangerous_guard: true,
        sandbox: None,
        shell_path: "/bin/bash".into(),
    }
}

fn exec(json: serde_json::Value) -> ExecPolicy {
    load_exec_policy(&json, "test-policy").unwrap()
}

#[tokio::test]
async fn dangerous_command_asks_even_in_yolo() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.shell_policy = Some(policy(None));
    let hooks = Scripted::with_approvals(
        vec![bash_step("b1", "shutdown -h now"), final_step()],
        vec![ApprovalOutcome::Deny],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("shutdown")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let asked = events_of(&result, "approval_requested");
    assert_eq!(
        asked.len(),
        1,
        "dangerous command must ask in yolo: {:?}",
        result.events
    );
    assert!(
        asked[0].payload["action"]
            .as_str()
            .unwrap()
            .contains("dangerous command 'shutdown'"),
        "{}",
        asked[0].payload["action"]
    );
    let tr = events_of(&result, "tool_result");
    assert_eq!(tr[0].payload["is_error"], true);
    assert!(
        tr[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("not approved")
    );
}

#[tokio::test]
async fn rm_rf_outside_tmp_asks_in_yolo_but_tmp_is_allowed() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.shell_policy = Some(policy(None));
    let hooks = Scripted::with_approvals(
        vec![
            bash_step("b1", "rm -rf /tmp/build"),
            bash_step("b2", "rm -rf /root"),
            final_step(),
        ],
        vec![ApprovalOutcome::Deny],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("rm")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    let asked = events_of(&result, "approval_requested");
    assert_eq!(asked.len(), 1, "only /root asks: {:?}", result.events);
    assert!(
        asked[0].payload["args"]["command"]
            .as_str()
            .unwrap()
            .contains("/root")
    );
}

#[tokio::test]
async fn unanalyzable_command_asks_in_auto_but_not_in_yolo() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.shell_policy = Some(policy(None));
    let hooks = Scripted::with_approvals(
        vec![bash_step("b1", "$CMD --force"), final_step()],
        vec![ApprovalOutcome::Allow],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("run")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry.clone(), &hooks, &mut history, &mut emits).await;
    let asked = events_of(&result, "approval_requested");
    assert_eq!(
        asked.len(),
        1,
        "unanalyzable asks in auto: {:?}",
        result.events
    );
    assert!(
        asked[0].payload["action"]
            .as_str()
            .unwrap()
            .contains("could not be analyzed")
    );

    // In yolo the unanalyzable verdict does not ask (auto-mode base allows).
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.shell_policy = Some(policy(None));
    let hooks = Scripted::new(vec![bash_step("b2", "$CMD --force"), final_step()]);
    let mut history = vec![omnicode_providers::Message::user("run")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert!(events_of(&result, "approval_requested").is_empty());
}

#[tokio::test]
async fn exec_policy_forbidden_denies_in_yolo() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.shell_policy = Some(policy(Some(exec(serde_json::json!({
        "version": 1,
        "rules": [{"decision": "forbidden", "prefix": "terraform destroy", "sticky": true}]
    })))));
    let hooks = Scripted::new(vec![
        bash_step("b1", "terraform destroy -auto-approve"),
        final_step(),
    ]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("destroy")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let tr = events_of(&result, "tool_result");
    assert_eq!(tr[0].payload["is_error"], true);
    let out = tr[0].payload["output"].as_str().unwrap();
    assert!(out.contains("refused by exec policy"), "{out}");
    assert!(out.contains("Do not retry"), "{out}");
    assert!(events_of(&result, "approval_requested").is_empty());
}

#[tokio::test]
async fn exec_policy_allow_runs_without_asking_in_auto() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.shell_policy = Some(policy(Some(exec(serde_json::json!({
        "version": 1,
        "rules": [{"decision": "allow", "prefix": "printf"}]
    })))));
    let hooks = Scripted::new(vec![bash_step("b1", "printf allowed"), final_step()]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("run")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert!(events_of(&result, "approval_requested").is_empty());
    let tr = events_of(&result, "tool_result");
    assert_eq!(
        tr[0].payload["is_error"], false,
        "{}",
        tr[0].payload["output"]
    );
    assert!(
        tr[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("allowed")
    );
}

#[tokio::test]
async fn exec_policy_prompt_asks_and_session_approval_satisfies_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "auto".into();
    cfg.shell_policy = Some(policy(Some(exec(serde_json::json!({
        "version": 1,
        "rules": [{"decision": "prompt", "prefix": "printf"}]
    })))));
    let hooks = Scripted::with_approvals(
        vec![
            bash_step("b1", "printf one"),
            bash_step("b2", "printf one"),
            final_step(),
        ],
        vec![ApprovalOutcome::AllowSession],
    );
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("run twice")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert_eq!(result.outcome, TurnOutcome::Completed);
    // First call asks; the second reuses the exact-command session approval.
    assert_eq!(events_of(&result, "approval_requested").len(), 1);
    let asked = hooks.asked.lock().unwrap();
    assert!(
        asked[0]
            .action
            .contains("exec policy requires confirmation"),
        "{}",
        asked[0].action
    );
    assert_eq!(events_of(&result, "tool_result").len(), 2);
}

fn sandbox(network_shared: bool) -> omnicode_sandbox::SandboxSettings {
    omnicode_sandbox::SandboxSettings {
        mode: omnicode_sandbox::SandboxMode::Auto,
        backend: None,
        network_shared,
        write_roots: None,
        deny_read_paths: Vec::new(),
        cgroup_limits: Default::default(),
    }
}

#[tokio::test]
async fn exec_policy_hosts_amendment_refuses_the_command() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let mut shell = policy(Some(exec(serde_json::json!({
        "version": 1,
        "rules": [{"decision": "allow", "prefix": "curl", "hosts": ["api.example.com"]}]
    }))));
    // Network-isolated sandbox: loopback proxy is unreachable -> old refusal.
    shell.sandbox = Some(Arc::new(sandbox(false)));
    cfg.shell_policy = Some(shell);
    let hooks = Scripted::new(vec![
        bash_step("b1", "curl https://api.example.com/x"),
        final_step(),
    ]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("curl")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let tr = events_of(&result, "tool_result");
    assert_eq!(tr[0].payload["is_error"], true);
    let out = tr[0].payload["output"].as_str().unwrap();
    assert!(out.contains("api.example.com"), "{out}");
    assert!(out.contains("Command not run"), "{out}");
}

#[tokio::test]
async fn exec_policy_hosts_amendment_passes_with_explicit_network_shared() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    let mut shell = policy(Some(exec(serde_json::json!({
        "version": 1,
        "rules": [{"decision": "allow", "prefix": "printf", "hosts": ["api.example.com"]}]
    }))));
    shell.sandbox = Some(Arc::new(sandbox(true)));
    cfg.shell_policy = Some(shell);
    let hooks = Scripted::new(vec![bash_step("b1", "printf broker-ok"), final_step()]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("printf")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    let tr = events_of(&result, "tool_result");
    assert_eq!(tr[0].payload["is_error"], false, "{:?}", tr[0].payload);
    let out = tr[0].payload["output"].as_str().unwrap();
    assert!(out.contains("broker-ok"), "{out}");
}

#[tokio::test]
async fn dangerous_command_guard_can_be_disabled() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = AgentConfig::new(dir.path(), "test-model");
    cfg.permission_mode = "yolo".into();
    cfg.shell_policy = Some(ShellPolicy {
        exec: None,
        dangerous_guard: false,
        sandbox: None,
        shell_path: "/bin/bash".into(),
    });
    let hooks = Scripted::new(vec![bash_step("b1", "printf ok"), final_step()]);
    let registry = Arc::new(registry());
    let mut history = vec![omnicode_providers::Message::user("run")];
    let mut emits = Vec::new();
    let result = run_turn(&cfg, registry, &hooks, &mut history, &mut emits).await;
    assert!(events_of(&result, "approval_requested").is_empty());
}
