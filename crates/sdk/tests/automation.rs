//! SDK automation runtime tests: tools/port, shell & prompt actions, fake
//! clock, deterministic run sessions and durable events (spec 0020d).

use std::sync::Arc;

use omnicode_config::Config;
use omnicode_sdk::Harness;
use omnicode_sdk::cron::ManualClock;
use omnicode_sdk::cron_runtime;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::tools::ToolContext;
use omnicode_sdk::tools::builtins::registry;
use serde_json::json;

#[tokio::test]
async fn automation_tools_shell_action_and_outcome_events() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("automations").unwrap();
    let config = Config::default();
    let base = 1_767_268_800_000i64;
    let clock = Arc::new(ManualClock::new(base));
    let port = cron_runtime::automation_port_with_clock(&handle, &config, &work, clock.clone());
    let ctx = ToolContext::new(&work).with_automation_port(port.clone());
    let create_tool = registry().resolve("AutomationCreate").unwrap().tool.clone();
    let args = json!({
        "name": "shell job",
        "trigger": {"type": "at", "at": "in 1 minute"},
        "action": {"type": "shell", "command": "printf sdk-shell"},
        "directory": work.display().to_string(),
    });
    let created = create_tool.execute(args, &ctx).await;
    assert!(!created.is_error, "{}", created.content);
    let id = created
        .content
        .lines()
        .find_map(|l| l.strip_prefix("id: "))
        .expect("automation id")
        .to_string();
    assert!(id.starts_with("aut_"), "{id}");
    assert!(created.content.contains("status: active"));
    let events = handle.events().unwrap();
    let created_event = events
        .iter()
        .find(|e| e.kind == "automation_created")
        .expect("automation_created event");
    assert_eq!(created_event.payload["automation_id"], id);
    assert_eq!(created_event.payload["name"], "shell job");

    // Code actions are a typed unavailable stub until W5-08.
    let code = create_tool
        .execute(
            json!({
                "name": "code job",
                "trigger": {"type": "at", "at": "in 1 minute"},
                "action": {"type": "code", "code": "return 1"}
            }),
            &ctx,
        )
        .await;
    assert!(code.is_error);
    assert!(
        code.content.contains("Automation action unavailable")
            && code.content.contains("CodeMode (W5-08)"),
        "{}",
        code.content
    );

    // Fake clock fires the shell action at due time.
    clock.set(base + 60_000);
    let report =
        cron_runtime::tick_automations_with_clock(&handle, &config, &work, clock.clone()).unwrap();
    assert_eq!(report.runs.len(), 1);
    assert_eq!(report.runs[0].automation_id, id);
    assert_eq!(report.runs[0].output.as_deref(), Some("sdk-shell"));
    assert_eq!(report.runs[0].outcome.as_str(), "fired");
    let events = handle.events().unwrap();
    let outcome = events
        .iter()
        .rfind(|e| e.kind == "automation_outcome")
        .expect("automation_outcome event");
    assert_eq!(outcome.payload["automation_id"], id);
    assert_eq!(outcome.payload["outcome"], "fired");
    assert_eq!(outcome.payload["output"], "sdk-shell");
    let list = registry().resolve("AutomationList").unwrap().tool.clone();
    let listed = list.execute(json!({}), &ctx).await;
    assert!(!listed.is_error, "{}", listed.content);
    assert!(
        listed.content.contains("status: done"),
        "{}",
        listed.content
    );
    assert!(listed.content.contains("runCount: 1"), "{}", listed.content);
    assert!(listed.content.contains("lastOutput: \"sdk-shell\""));
}

#[tokio::test]
async fn automation_prompt_action_uses_existing_and_deterministic_run_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("automations").unwrap();
    let config = Config::default();
    let base = 1_767_268_800_000i64;
    let clock = Arc::new(ManualClock::new(base));
    let port = cron_runtime::automation_port_with_clock(&handle, &config, &work, clock.clone());
    let ctx = ToolContext::new(&work).with_automation_port(port.clone());
    let create_tool = registry().resolve("AutomationCreate").unwrap().tool.clone();

    // Deterministic run session for a subagent/model prompt action.
    let created = create_tool
        .execute(
            json!({
                "name": "nightly check",
                "trigger": {"type": "at", "at": "in 1 minute"},
                "action": {
                    "type": "prompt",
                    "prompt": "nightly check",
                    "to": {"subagent": "coder", "model": "openai/gpt-5"}
                }
            }),
            &ctx,
        )
        .await;
    assert!(!created.is_error, "{}", created.content);
    let id = created
        .content
        .lines()
        .find_map(|l| l.strip_prefix("id: "))
        .unwrap()
        .to_string();
    clock.set(base + 60_000);
    let report =
        cron_runtime::tick_automations_with_clock(&handle, &config, &work, clock.clone()).unwrap();
    assert_eq!(report.runs.len(), 1);
    let run_session = format!("ses_{id}_1");
    assert_eq!(
        report.runs[0].session_id.as_deref(),
        Some(run_session.as_str())
    );
    assert!(
        report.runs[0]
            .output
            .as_deref()
            .unwrap()
            .contains("Prompt queued")
    );
    let run_handle = Harness::open(&home)
        .unwrap()
        .get_session(&run_session)
        .unwrap();
    let events = run_handle.events().unwrap();
    let injected = events
        .iter()
        .find(|e| e.kind == "prompt_submitted")
        .expect("automation prompt event in run session");
    assert_eq!(injected.payload["source"], "automation");
    assert_eq!(injected.payload["synthetic"], true);
    assert_eq!(injected.payload["automation_id"], id);
    assert_eq!(injected.payload["run"], 1);
    assert_eq!(injected.payload["subagent"], "coder");
    assert_eq!(injected.payload["model"], "openai/gpt-5");
    assert!(
        injected.payload["text"]
            .as_str()
            .unwrap()
            .contains("nightly check")
    );

    // Existing-session prompt target appends to the author session.
    let existing = create_tool
        .execute(
            json!({
                "name": "ping existing",
                "trigger": {"type": "at", "at": "in 1 minute"},
                "action": {
                    "type": "prompt",
                    "prompt": "ping existing",
                    "to": {"session": handle.id()}
                }
            }),
            &ctx,
        )
        .await;
    assert!(!existing.is_error, "{}", existing.content);
    let id2 = existing
        .content
        .lines()
        .find_map(|l| l.strip_prefix("id: "))
        .unwrap()
        .to_string();
    clock.set(base + 120_000);
    let report =
        cron_runtime::tick_automations_with_clock(&handle, &config, &work, clock.clone()).unwrap();
    assert_eq!(report.runs.len(), 1);
    assert_eq!(report.runs[0].automation_id, id2);
    assert_eq!(
        report.runs[0].session_id.as_deref(),
        Some(handle.id().as_str())
    );
    let injected = handle
        .events()
        .unwrap()
        .into_iter()
        .rev()
        .find(|e| {
            e.kind == "prompt_submitted"
                && e.payload["source"] == "automation"
                && e.payload["automation_id"] == id2
        })
        .expect("existing session automation prompt");
    assert_eq!(injected.payload["text"], "ping existing");

    // Pause/resume/delete round-trip through the port-backed tools.
    let control = create_tool
        .execute(
            json!({
                "name": "control me",
                "trigger": {"type": "event", "server": "ci", "event": "build.changed"},
                "action": {"type": "shell", "command": "true"}
            }),
            &ctx,
        )
        .await;
    assert!(!control.is_error, "{}", control.content);
    let control_id = control
        .content
        .lines()
        .find_map(|l| l.strip_prefix("id: "))
        .unwrap()
        .to_string();
    let pause = registry().resolve("AutomationPause").unwrap().tool.clone();
    let paused = pause.execute(json!({"id": control_id}), &ctx).await;
    assert!(!paused.is_error, "{}", paused.content);
    assert!(paused.content.contains("Paused automation"));
    let resume = registry().resolve("AutomationResume").unwrap().tool.clone();
    let resumed = resume.execute(json!({"id": control_id}), &ctx).await;
    assert!(!resumed.is_error, "{}", resumed.content);
    let delete = registry().resolve("AutomationDelete").unwrap().tool.clone();
    let deleted = delete.execute(json!({"id": control_id}), &ctx).await;
    assert!(!deleted.is_error, "{}", deleted.content);
    assert!(deleted.content.contains("Deleted automation"));
}
