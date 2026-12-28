//! Cron tool copy, schema, validation and output tests (spec 0020d).

mod cron_common;

use cron_common::{FakeCronPort, sample_automation};
use omnicode_tools::builtins::registry;
use omnicode_tools::{SideEffect, ToolContext};
use serde_json::json;

fn ctx(port: std::sync::Arc<FakeCronPort>) -> ToolContext {
    ToolContext::new("/tmp").with_cron_port(port)
}

#[tokio::test]
async fn cron_tool_copy_schema_and_policy_metadata() {
    let reg = registry();
    let create = reg.resolve("CronCreate").expect("CronCreate").meta.clone();
    assert!(!create.read_only);
    assert!(!create.destructive);
    assert_eq!(create.side_effect, SideEffect::External);
    assert!(create.description.contains("5-field cron"));
    assert!(create.description.contains("7-day stale behavior"));
    assert!(create.description.contains("Cron-fire envelope"));
    assert!(create.description.contains("Coalesce semantics"));
    assert_eq!(create.parameters["additionalProperties"], false);
    let required: Vec<&str> = create.parameters["required"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(required, vec!["cron", "prompt"]);
    assert_eq!(create.parameters["properties"]["cron"]["type"], "string");
    assert_eq!(
        create.parameters["properties"]["recurring"]["type"],
        "boolean"
    );

    let list = reg.resolve("CronList").expect("CronList").meta.clone();
    assert!(list.read_only);
    assert_eq!(list.side_effect, SideEffect::None);
    assert_eq!(list.parameters["additionalProperties"], false);
    assert!(list.description.contains("cron_jobs: 0"));

    let delete = reg.resolve("CronDelete").expect("CronDelete").meta.clone();
    assert!(!delete.read_only);
    assert!(delete.destructive);
    assert_eq!(delete.side_effect, SideEffect::External);
    assert_eq!(delete.parameters["required"], json!(["id"]));
    assert!(delete.description.contains("No cron job with id"));

    // Automation tools are registered with matching policy flags.
    let auto_create = reg
        .resolve("AutomationCreate")
        .expect("AutomationCreate")
        .meta
        .clone();
    assert_eq!(auto_create.side_effect, SideEffect::External);
    assert_eq!(
        auto_create.parameters["required"],
        json!(["name", "trigger", "action"])
    );
    let auto_list = reg
        .resolve("AutomationList")
        .expect("AutomationList")
        .meta
        .clone();
    assert!(auto_list.read_only);
    assert_eq!(auto_list.side_effect, SideEffect::None);
    assert!(reg.resolve("AutomationPause").is_some());
    assert!(reg.resolve("AutomationResume").is_some());
    assert!(reg.resolve("AutomationDelete").unwrap().meta.destructive);
    let _ = sample_automation("aut_1", "x");
}

#[tokio::test]
async fn cron_create_output_normalization_and_errors() {
    let port = FakeCronPort::new(1_767_268_860_000, Vec::new());
    let tool = registry().resolve("CronCreate").unwrap().tool.clone();
    let result = tool
        .execute(
            json!({
                "cron": "  */5\n*\t*\t*\t*  ",
                "prompt": "check status"
            }),
            &ctx(port.clone()),
        )
        .await;
    assert!(!result.is_error, "{}", result.content);
    assert_eq!(
        result.content,
        "id: deadbeef\ncron: */5 * * * *\nhumanSchedule: every 5 minutes\nrecurring: true\nnextFireAt: 2026-01-01T12:05:00+00:00"
    );
    assert_eq!(result.output.as_ref().unwrap()["id"], "deadbeef");
    assert_eq!(
        result.output.as_ref().unwrap()["humanSchedule"],
        "every 5 minutes"
    );
    assert_eq!(
        result.output.as_ref().unwrap()["nextFireAt"],
        "2026-01-01T12:05:00+00:00"
    );
    assert_eq!(result.metadata.as_ref().unwrap()["job_id"], "deadbeef");
    {
        let requests = port.created.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].cron, "*/5 * * * *");
        assert_eq!(requests[0].prompt, "check status");
        assert!(requests[0].recurring);
    }

    // Explicit recurring=false.
    let one = tool
        .execute(
            json!({"cron": "0 12 * * *", "prompt": "noon", "recurring": false}),
            &ctx(port.clone()),
        )
        .await;
    assert!(!one.is_error, "{}", one.content);
    assert!(one.content.contains("recurring: false"));
    assert!(!port.created.lock().unwrap()[1].recurring);

    // Prompt validation errors happen before the port.
    let empty = tool
        .execute(
            json!({"cron": "*/5 * * * *", "prompt": "   "}),
            &ctx(port.clone()),
        )
        .await;
    assert!(empty.is_error);
    assert_eq!(empty.content, "Prompt must not be empty.");
    let big = "y".repeat(8193);
    let too_big = tool
        .execute(
            json!({"cron": "*/5 * * * *", "prompt": big}),
            &ctx(port.clone()),
        )
        .await;
    assert!(too_big.is_error);
    assert_eq!(too_big.content, "Prompt exceeds 8192 bytes (got 8193).");
    let missing = tool
        .execute(json!({"cron": "*/5 * * * *"}), &ctx(port.clone()))
        .await;
    assert!(missing.is_error);
    assert!(missing.content.contains("missing 'prompt'"));

    // Port error passes through verbatim (disabled copy).
    *port.create_error.lock().unwrap() =
        Some("Cron scheduling is disabled (OMNICODE_DISABLE_CRON=1).".into());
    let disabled = tool
        .execute(json!({"cron": "*/5 * * * *", "prompt": "x"}), &ctx(port))
        .await;
    assert!(disabled.is_error);
    assert_eq!(
        disabled.content,
        "Cron scheduling is disabled (OMNICODE_DISABLE_CRON=1)."
    );

    // Missing port fails closed.
    let no_port = tool
        .execute(
            json!({"cron": "*/5 * * * *", "prompt": "x"}),
            &ToolContext::new("/tmp"),
        )
        .await;
    assert!(no_port.is_error);
    assert_eq!(no_port.content, "cron port unavailable");
}

#[tokio::test]
async fn cron_list_records_separator_preview_and_age() {
    let tool = registry().resolve("CronList").unwrap().tool.clone();
    let empty = FakeCronPort::new(1_767_268_860_000, Vec::new());
    let result = tool.execute(json!({}), &ctx(empty)).await;
    assert!(!result.is_error);
    assert_eq!(result.content, "cron_jobs: 0\nNo cron jobs scheduled.");
    assert_eq!(result.metadata.as_ref().unwrap()["cron_jobs"], 0);

    let now = 1_767_268_860_000 + 8 * 86_400_000;
    let mut stale = FakeCronPort::job("bbbbbbbb", "old", 1_767_268_860_000);
    stale.cron = "0 12 * * *".into();
    stale.human_schedule = "at 12:00 every day".into();
    stale.recurring = false;
    stale.stale = true;
    let port = FakeCronPort::new(
        now,
        vec![
            FakeCronPort::job("aaaaaaaa", "hi", 1_767_268_860_000),
            stale,
        ],
    );
    let result = tool.execute(json!({}), &ctx(port)).await;
    assert!(!result.is_error, "{}", result.content);
    let text = result.content;
    assert!(text.starts_with("cron_jobs: 2\n"), "{text}");
    assert_eq!(text.matches("\n---\n").count(), 1);
    assert!(text.contains("id: aaaaaaaa\ncron: */5 * * * *\nhumanSchedule: every 5 minutes\nprompt: \"hi\"\nnextFireAt: 2026-01-01T12:05:00+00:00\nrecurring: true\nageDays: 8.00\nstale: false"), "{text}");
    assert!(text.contains("cron: 0 12 * * *"));
    assert!(text.contains("recurring: false"));
    assert!(text.contains("stale: true"));
    let output = result.output.as_ref().unwrap();
    assert_eq!(output["jobs"][0]["humanSchedule"], "every 5 minutes");
    assert_eq!(output["jobs"][1]["stale"], true);
    assert_eq!(result.metadata.as_ref().unwrap()["cron_jobs"], 2);

    // Long/UTF-8 prompt preview truncates safely and stays JSON encoded.
    let long = "你".repeat(100);
    let mut job = FakeCronPort::job("cccccccc", &long, now);
    job.next_fire_at = None;
    let port = FakeCronPort::new(now, vec![job]);
    let result = tool.execute(json!({}), &ctx(port)).await;
    let text = result.content;
    let line = text.lines().find(|l| l.starts_with("prompt: ")).unwrap();
    assert!(line.contains("…(truncated)"), "{line}");
    assert!(!line.contains('\u{fffd}'));
    let parsed: String = serde_json::from_str(&line["prompt: ".len()..]).unwrap();
    assert!(parsed.ends_with("…(truncated)"));
    assert!(parsed.len() <= 200 + "…(truncated)".len());
    assert!(text.contains("nextFireAt: null"));

    // Newlines stay on one JSON-encoded line.
    let port = FakeCronPort::new(now, vec![FakeCronPort::job("dddddddd", "a\nb", now)]);
    let result = tool.execute(json!({}), &ctx(port)).await;
    assert!(result.content.contains("prompt: \"a\\nb\""));
}

#[tokio::test]
async fn cron_delete_validates_ids_and_reports_missing() {
    let port = FakeCronPort::new(
        1_767_268_860_000,
        vec![FakeCronPort::job("deadbeef", "hi", 0)],
    );
    let tool = registry().resolve("CronDelete").unwrap().tool.clone();
    for bad in ["GGGGGGGG", "deadbee", "zzzzzzzz", ""] {
        let result = tool.execute(json!({"id": bad}), &ctx(port.clone())).await;
        assert!(result.is_error, "{bad}");
        assert!(
            result.content.contains("Invalid cron job id"),
            "{}",
            result.content
        );
    }
    assert!(port.deleted.lock().unwrap().is_empty());
    let deleted = tool
        .execute(json!({"id": "deadbeef"}), &ctx(port.clone()))
        .await;
    assert!(!deleted.is_error, "{}", deleted.content);
    assert_eq!(deleted.content, "Deleted cron job deadbeef.");
    assert_eq!(deleted.output.as_ref().unwrap()["deleted"], true);
    let missing = tool
        .execute(json!({"id": "deadbeef"}), &ctx(port.clone()))
        .await;
    assert!(missing.is_error);
    assert_eq!(missing.content, "No cron job with id deadbeef.");
    assert_eq!(port.deleted.lock().unwrap().len(), 2);
    let absent = tool.execute(json!({}), &ctx(port)).await;
    assert!(absent.is_error);
}
