//! Automation tool validation/copy/output tests (spec 0020d).

mod cron_common;

use cron_common::{FakeAutomationPort, sample_automation};
use omnicode_tools::ToolContext;
use omnicode_tools::builtins::registry;
use serde_json::json;

fn ctx(port: std::sync::Arc<FakeAutomationPort>) -> ToolContext {
    ToolContext::new("/tmp").with_automation_port(port)
}

#[tokio::test]
async fn automation_create_validates_trigger_and_action_shapes() {
    let port = FakeAutomationPort::new(Vec::new());
    let tool = registry().resolve("AutomationCreate").unwrap().tool.clone();
    let good = json!({
        "name": "morning",
        "trigger": {"type": "cron", "cron": "0 9 * * 1-5", "tz": "UTC"},
        "action": {"type": "prompt", "prompt": "check status", "to": {"subagent": "coder", "model": "openai/gpt-5"}}
    });
    let result = tool.execute(good.clone(), &ctx(port.clone())).await;
    assert!(!result.is_error, "{}", result.content);
    assert!(
        result.content.contains("id: aut_00000001"),
        "{}",
        result.content
    );
    assert!(result.content.contains("name: morning"));
    assert!(result.content.contains("status: active"));
    assert!(
        result
            .content
            .contains("nextDueAt: 2026-01-02T09:00:00+00:00")
    );
    assert_eq!(result.output.as_ref().unwrap()["runCount"], 0);
    assert_eq!(result.output.as_ref().unwrap()["status"], "active");
    {
        let created = port.created.lock().unwrap();
        assert_eq!(created.len(), 1);
        assert_eq!(created[0].name, "morning");
        assert_eq!(created[0].trigger["type"], "cron");
    }

    // Unknown trigger/action keys and bad shapes fail validation before the port.
    let bad_cases = [
        (
            json!({"name": "x", "trigger": {"type": "at", "at": "in 1 minute", "bogus": 1}, "action": {"type": "shell", "command": "true"}}),
            "unknown trigger field",
        ),
        (
            json!({"name": "x", "trigger": {"type": "nope"}, "action": {"type": "shell", "command": "true"}}),
            "trigger.type must be",
        ),
        (
            json!({"name": "x", "trigger": {"type": "at"}, "action": {"type": "shell", "command": "true"}}),
            "trigger.at must be a non-empty string",
        ),
        (
            json!({"name": "x", "trigger": {"type": "event", "server": "ci"}, "action": {"type": "shell", "command": "true"}}),
            "trigger.event must be a non-empty string",
        ),
        (
            json!({"name": "x", "trigger": {"type": "at", "at": "in 1 minute"}, "action": {"type": "prompt"}}),
            "action.prompt must be a non-empty string",
        ),
        (
            json!({"name": "x", "trigger": {"type": "at", "at": "in 1 minute"}, "action": {"type": "prompt", "prompt": "x", "to": {"bogus": 1}}}),
            "unknown action.to field",
        ),
        (
            json!({"name": "x", "trigger": {"type": "at", "at": "in 1 minute"}, "action": {"type": "shell"}}),
            "action.command must be a non-empty string",
        ),
        (
            json!({"name": "x", "trigger": {"type": "at", "at": "in 1 minute"}, "action": {"type": "wat"}}),
            "action.type must be",
        ),
        (
            json!({"name": "  ", "trigger": {"type": "at", "at": "in 1 minute"}, "action": {"type": "shell", "command": "true"}}),
            "name",
        ),
    ];
    for (args, expected) in bad_cases {
        let result = tool.execute(args, &ctx(port.clone())).await;
        assert!(result.is_error, "expected error for {expected}");
        assert!(
            result.content.contains(expected),
            "wanted {expected:?} in {}",
            result.content
        );
    }
    assert_eq!(port.created.lock().unwrap().len(), 1);

    // Port errors pass through; code action typed-unavailable flows through too.
    *port.create_error.lock().unwrap() =
        Some("Automation action unavailable: code action requires CodeMode (W5-08)".into());
    let code = tool
        .execute(
            json!({
                "name": "script",
                "trigger": {"type": "at", "at": "in 1 minute"},
                "action": {"type": "code", "code": "return 1", "args": {"x": 1}}
            }),
            &ctx(port.clone()),
        )
        .await;
    assert!(code.is_error);
    assert!(code.content.contains("code action requires CodeMode"));
    let no_port = tool
        .execute(
            json!({
                "name": "x",
                "trigger": {"type": "at", "at": "in 1 minute"},
                "action": {"type": "shell", "command": "true"}
            }),
            &ToolContext::new("/tmp"),
        )
        .await;
    assert!(no_port.is_error);
    assert_eq!(no_port.content, "automation port unavailable");
}

#[tokio::test]
async fn automation_list_pause_resume_delete_copy() {
    let reg = registry();
    let list = reg.resolve("AutomationList").unwrap().tool.clone();
    let empty = FakeAutomationPort::new(Vec::new());
    let result = list.execute(json!({}), &ctx(empty)).await;
    assert!(!result.is_error);
    assert_eq!(result.content, "automations: 0\nNo automations.");
    assert_eq!(result.metadata.as_ref().unwrap()["automations"], 0);

    let mut second = sample_automation("aut_bbbbbbbb", "daily report");
    second.status = "paused".into();
    second.run_count = 3;
    second.last_outcome = Some("fired".into());
    second.last_output = Some("sent\nreport".into());
    let port = FakeAutomationPort::new(vec![sample_automation("aut_aaaaaaaa", "morning"), second]);
    let result = list.execute(json!({}), &ctx(port.clone())).await;
    assert!(!result.is_error, "{}", result.content);
    let text = result.content;
    assert!(text.starts_with("automations: 2\n"), "{text}");
    assert_eq!(text.matches("\n---\n").count(), 1);
    assert!(text.contains("id: aut_aaaaaaaa\nname: morning"));
    assert!(text.contains("status: paused"));
    assert!(text.contains("runCount: 3"));
    assert!(text.contains("lastOutcome: fired"));
    assert!(text.contains("lastOutput: \"sent report\""));
    assert_eq!(
        result.output.as_ref().unwrap()["automations"][1]["name"],
        "daily report"
    );

    let pause = reg.resolve("AutomationPause").unwrap().tool.clone();
    let paused = pause
        .execute(json!({"id": "aut_aaaaaaaa"}), &ctx(port.clone()))
        .await;
    assert!(!paused.is_error, "{}", paused.content);
    assert_eq!(paused.content, "Paused automation aut_aaaaaaaa.");
    assert_eq!(paused.output.as_ref().unwrap()["status"], "paused");
    assert_eq!(port.paused.lock().unwrap().as_slice(), &["aut_aaaaaaaa"]);

    let resume = reg.resolve("AutomationResume").unwrap().tool.clone();
    let resumed = resume
        .execute(json!({"id": "aut_aaaaaaaa"}), &ctx(port.clone()))
        .await;
    assert!(!resumed.is_error, "{}", resumed.content);
    assert_eq!(resumed.content, "Resumed automation aut_aaaaaaaa.");
    assert_eq!(port.resumed.lock().unwrap().as_slice(), &["aut_aaaaaaaa"]);

    let delete = reg.resolve("AutomationDelete").unwrap().tool.clone();
    let deleted = delete
        .execute(json!({"id": "aut_aaaaaaaa"}), &ctx(port.clone()))
        .await;
    assert!(!deleted.is_error, "{}", deleted.content);
    assert_eq!(deleted.content, "Deleted automation aut_aaaaaaaa.");
    let missing = delete
        .execute(json!({"id": "aut_aaaaaaaa"}), &ctx(port.clone()))
        .await;
    assert!(missing.is_error);
    assert_eq!(missing.content, "No automation with id aut_aaaaaaaa.");

    for bad in ["nope", "aut_", "aut bad"] {
        let result = delete.execute(json!({"id": bad}), &ctx(port.clone())).await;
        assert!(result.is_error);
        assert!(
            result.content.contains("Invalid automation id"),
            "{}",
            result.content
        );
    }
    assert_eq!(port.deleted.lock().unwrap().len(), 2);
}
