//! EnterPlanMode, NotifyUser and RequestPermissions tests (spec 0021e).

use std::sync::{Arc, Mutex};

use omnicode_tools::contract::{CallRequest, SideEffect, ToolContext};
use omnicode_tools::ports::{NotifyPort, PermissionGrant, PermissionPort, PermissionRuleRequest};
use omnicode_tools::{Registry, Scheduler, builtins};
use serde_json::{Value, json};

fn registry() -> Arc<Registry> {
    Arc::new(builtins::registry())
}

async fn run(
    sched: &Scheduler,
    registry: &Arc<Registry>,
    ctx: &ToolContext,
    name: &str,
    args: Value,
) -> omnicode_tools::ToolResult {
    sched
        .run_one(
            registry,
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
async fn enter_plan_mode_guidance_state_and_plan_file() {
    let dir = tempfile::tempdir().unwrap();
    let plan_file = dir.path().join("plans").join("plan.md");
    let mut ctx = ToolContext::new(dir.path());
    ctx.facts.insert("plan_mode".into(), json!(false));
    ctx.facts
        .insert("plan_file".into(), json!(plan_file.display().to_string()));
    let sched = Scheduler::new();
    let registry = registry();
    let meta = registry.resolve("EnterPlanMode").unwrap().meta.clone();
    assert!(
        meta.parameters["properties"]
            .as_object()
            .unwrap()
            .is_empty()
    );
    assert_eq!(meta.side_effect, SideEffect::Session);

    let res = run(&sched, &registry, &ctx, "EnterPlanMode", json!({})).await;
    assert!(!res.is_error, "{}", res.content);
    assert!(
        res.content.contains("Plan mode is now active"),
        "{}",
        res.content
    );
    assert!(
        res.content
            .contains(&format!("Plan file: {}", plan_file.display())),
        "{}",
        res.content
    );
    assert!(res.content.contains("ExitPlanMode"));
    assert_eq!(res.metadata.unwrap()["plan_mode"], true);
    assert!(plan_file.parent().unwrap().is_dir(), "plan dir ensured");

    ctx.facts.insert("plan_mode".into(), json!(true));
    let already = run(&sched, &registry, &ctx, "EnterPlanMode", json!({})).await;
    assert!(already.is_error, "{}", already.content);
    assert!(
        already.content.contains("already active"),
        "{}",
        already.content
    );

    let mut ctx = ToolContext::new(dir.path());
    ctx.facts.insert("plan_mode".into(), json!(false));
    let no_path = run(&sched, &registry, &ctx, "EnterPlanMode", json!({})).await;
    assert!(!no_path.is_error, "{}", no_path.content);
    assert!(
        no_path.content.contains("no plan file path is available"),
        "{}",
        no_path.content
    );
}

struct FakeNotify {
    seen: Arc<Mutex<Vec<String>>>,
    fail: bool,
}

impl NotifyPort for FakeNotify {
    fn notify(&self, message: &str) -> Result<(), String> {
        self.seen.lock().unwrap().push(message.to_string());
        if self.fail {
            Err("display offline".into())
        } else {
            Ok(())
        }
    }
}

#[tokio::test]
async fn notify_user_flag_suppression_delivery_and_port() {
    let dir = tempfile::tempdir().unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut ctx = ToolContext::new(dir.path()).with_notify_port(Arc::new(FakeNotify {
        seen: seen.clone(),
        fail: false,
    }));
    ctx.facts.insert("notify_user".into(), json!(false));
    let meta = registry.resolve("NotifyUser").unwrap().meta.clone();
    assert!(meta.read_only);

    let empty = run(
        &sched,
        &registry,
        &ctx,
        "NotifyUser",
        json!({"message": "  "}),
    )
    .await;
    assert!(
        empty.is_error && empty.content == "message must not be empty.",
        "{}",
        empty.content
    );

    let off = run(
        &sched,
        &registry,
        &ctx,
        "NotifyUser",
        json!({"message": "Working on it"}),
    )
    .await;
    assert!(!off.is_error);
    assert_eq!(
        off.content,
        "Notifications are disabled; the update was not displayed."
    );
    assert!(off.note.is_none());
    assert!(seen.lock().unwrap().is_empty());

    ctx.facts.insert("notify_user".into(), json!(true));
    let on = run(
        &sched,
        &registry,
        &ctx,
        "NotifyUser",
        json!({"message": "**Found** the cause"}),
    )
    .await;
    assert!(!on.is_error, "{}", on.content);
    assert_eq!(on.content, "Update shown to the user.");
    let note: Value = serde_json::from_str(on.note.as_deref().unwrap()).unwrap();
    assert_eq!(note["kind"], "notify_user");
    assert_eq!(note["message"], "**Found** the cause");
    assert_eq!(on.metadata.unwrap()["notified"], true);
    assert_eq!(seen.lock().unwrap().as_slice(), ["**Found** the cause"]);

    let failing = ToolContext::new(dir.path()).with_notify_port(Arc::new(FakeNotify {
        seen: seen.clone(),
        fail: true,
    }));
    let mut failing = failing;
    failing.facts.insert("notify_user".into(), json!(true));
    let err = run(
        &sched,
        &registry,
        &failing,
        "NotifyUser",
        json!({"message": "hi"}),
    )
    .await;
    assert!(
        err.is_error && err.content.contains("notify failed"),
        "{}",
        err.content
    );
}

struct FakePermission {
    seen: Arc<Mutex<Vec<PermissionRuleRequest>>>,
    grant: Result<PermissionGrant, String>,
}

impl PermissionPort for FakePermission {
    fn request(&self, rules: Vec<PermissionRuleRequest>) -> Result<PermissionGrant, String> {
        self.seen.lock().unwrap().extend(rules);
        self.grant.clone()
    }
}

#[tokio::test]
async fn request_permissions_schema_port_wiring_and_errors() {
    let dir = tempfile::tempdir().unwrap();
    let sched = Scheduler::new();
    let registry = registry();
    let meta = registry.resolve("RequestPermissions").unwrap().meta.clone();
    assert_eq!(meta.side_effect, SideEffect::External);

    let seen = Arc::new(Mutex::new(Vec::new()));
    let ctx = ToolContext::new(dir.path()).with_permission_port(Arc::new(FakePermission {
        seen: seen.clone(),
        grant: Ok(PermissionGrant {
            granted: vec!["Bash(git *)".into()],
            refused: vec!["Write(src/**): denied by policy".into()],
        }),
    }));
    let args = json!({"rules": [
        {"decision": "allow", "scope": "session-runtime", "pattern": "Bash(git *)", "reason": "run tests"},
        {"decision": "allow", "scope": "turn-override", "pattern": "Write(src/**)"}
    ]});
    let res = run(&sched, &registry, &ctx, "RequestPermissions", args).await;
    assert!(!res.is_error, "{}", res.content);
    assert!(
        res.content.contains("Granted: Bash(git *)"),
        "{}",
        res.content
    );
    assert!(
        res.content
            .contains("Refused Write(src/**): denied by policy"),
        "{}",
        res.content
    );
    assert_eq!(res.metadata.unwrap()["granted"][0], "Bash(git *)");
    {
        let captured = seen.lock().unwrap();
        assert_eq!(captured.len(), 2);
        assert_eq!(captured[0].decision, "allow");
        assert_eq!(captured[0].scope, "session-runtime");
        assert_eq!(captured[0].reason.as_deref(), Some("run tests"));
        assert_eq!(captured[1].pattern, "Write(src/**)");
    }

    let no_port = ToolContext::new(dir.path());
    let err = run(
        &sched,
        &registry,
        &no_port,
        "RequestPermissions",
        json!({"rules": [{"decision": "allow", "scope": "turn-override", "pattern": "Read"}]}),
    )
    .await;
    assert!(
        err.is_error && err.content.contains("permission port unavailable"),
        "{}",
        err.content
    );

    let denied = ToolContext::new(dir.path()).with_permission_port(Arc::new(FakePermission {
        seen: Arc::new(Mutex::new(Vec::new())),
        grant: Ok(PermissionGrant::default()),
    }));
    let none = run(
        &sched,
        &registry,
        &denied,
        "RequestPermissions",
        json!({"rules": [{"decision": "allow", "scope": "turn-override", "pattern": "Read"}]}),
    )
    .await;
    assert!(
        none.is_error && none.content.contains("No permission rules were granted"),
        "{}",
        none.content
    );

    let failing = ToolContext::new(dir.path()).with_permission_port(Arc::new(FakePermission {
        seen: Arc::new(Mutex::new(Vec::new())),
        grant: Err("host unavailable".into()),
    }));
    let err = run(
        &sched,
        &registry,
        &failing,
        "RequestPermissions",
        json!({"rules": [{"decision": "allow", "scope": "turn-override", "pattern": "Read"}]}),
    )
    .await;
    assert!(
        err.is_error && err.content.contains("permission request failed"),
        "{}",
        err.content
    );

    for (args, needle) in [
        (json!({"rules": []}), "at least one rule"),
        (
            json!({"rules": [{"decision": "maybe", "scope": "turn-override", "pattern": "Read"}]}),
            "decision",
        ),
        (
            json!({"rules": [{"decision": "allow", "scope": "project", "pattern": "Read"}]}),
            "scope",
        ),
        (
            json!({"rules": [{"decision": "allow", "scope": "turn-override", "pattern": " "}]}),
            "pattern",
        ),
    ] {
        let bad = run(&sched, &registry, &ctx, "RequestPermissions", args).await;
        assert!(
            bad.is_error && bad.content.contains(needle),
            "{}",
            bad.content
        );
    }
}
