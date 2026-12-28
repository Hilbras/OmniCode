//! `Agent` live-control actions and background-default tests (0019c).

mod agent_common;

use std::sync::Arc;

use agent_common::*;
use omnicode_tools::SubagentInfo;
use serde_json::json;

#[tokio::test]
async fn control_actions_list_steer_stop_continue() {
    let port = Arc::new(FakeBatchPort::default());
    port.infos.lock().unwrap().push(SubagentInfo {
        agent_id: "agent-1".into(),
        subagent_type: "coder".into(),
        description: "running task example".into(),
        parent_agent: "main".into(),
        depth: 1,
        role: "leaf".into(),
        status: "running".into(),
        provider: "p".into(),
        model: "m".into(),
        goal: "do work".into(),
        tool_count: 2,
        progress: "tools: Read".into(),
        transcript_path: Some("/tmp/agent-1/wire.jsonl".into()),
        ..SubagentInfo::default()
    });
    let ctx = context(port.clone());
    let listed = tool().execute(json!({"action": "list"}), &ctx).await;
    assert!(!listed.is_error, "{}", listed.content);
    assert!(
        listed.content.contains("agent-1 [running] coder"),
        "{}",
        listed.content
    );
    assert!(listed.content.contains("tools: Read"), "{}", listed.content);
    assert_eq!(listed.output.as_ref().unwrap().as_array().unwrap().len(), 1);

    let steer = tool()
        .execute(
            json!({"action": "steer", "subagent_id": "agent-1", "message": "change direction"}),
            &ctx,
        )
        .await;
    assert!(!steer.is_error, "{}", steer.content);
    assert!(
        steer.content.contains("Steered agent-1"),
        "{}",
        steer.content
    );
    assert_eq!(
        port.steers.lock().unwrap().as_slice(),
        &[("agent-1".to_string(), "change direction".to_string())]
    );
    let missing = tool()
        .execute(json!({"action": "steer", "subagent_id": "agent-1"}), &ctx)
        .await;
    assert!(missing.is_error);

    let stop = tool()
        .execute(json!({"action": "stop", "subagent_id": "agent-1"}), &ctx)
        .await;
    assert!(!stop.is_error, "{}", stop.content);
    assert!(stop.content.contains("Stopped agent-1"), "{}", stop.content);
    assert!(stop.content.contains("partial work"), "{}", stop.content);
    assert_eq!(stop.output.as_ref().unwrap()["stopped"], true);

    port.responses
        .lock()
        .unwrap()
        .push_back(Ok(FakeBatchPort::outcome(
            "agent-1",
            "continued answer",
            "completed",
        )));
    let cont = tool()
        .execute(
            json!({"action": "continue", "subagent_id": "agent-1", "message": "more work please"}),
            &ctx,
        )
        .await;
    assert!(!cont.is_error, "{}", cont.content);
    assert_eq!(cont.content, "continued answer");
    assert_eq!(cont.output.as_ref().unwrap()["resumed"], true);
    {
        let requests = port.requests.lock().unwrap();
        let last = requests.last().expect("continue spawn request");
        assert_eq!(last.resume.as_deref(), Some("agent-1"));
        assert_eq!(last.prompt, "more work please");
        assert_eq!(last.description, "continue subagent task");
        assert!(!last.run_in_background);
    }
    let unknown = tool().execute(json!({"action": "explode"}), &ctx).await;
    assert!(unknown.is_error);
    assert!(
        unknown.content.contains("unknown action"),
        "{}",
        unknown.content
    );
}

#[tokio::test]
async fn background_default_fact_and_explicit_override() {
    let port = Arc::new(FakeBatchPort::default());
    port.responses
        .lock()
        .unwrap()
        .push_back(Ok(FakeBatchPort::outcome("agent-9", "", "background")));
    let mut ctx = context(port.clone());
    ctx.facts
        .insert("subagent_background_by_default".into(), json!(true));
    let bg = tool()
        .execute(
            json!({"prompt": "do it later", "description": "background default check"}),
            &ctx,
        )
        .await;
    assert!(!bg.is_error, "{}", bg.content);
    assert!(
        bg.content.contains("started in the background"),
        "{}",
        bg.content
    );
    assert_eq!(bg.metadata.as_ref().unwrap()["status"], "background");
    assert!(port.requests.lock().unwrap()[0].run_in_background);

    port.responses
        .lock()
        .unwrap()
        .push_back(Ok(FakeBatchPort::outcome(
            "agent-10",
            "waited",
            "completed",
        )));
    let fg = tool()
        .execute(
            json!({
                "prompt": "do it now",
                "description": "foreground override check",
                "run_in_background": false
            }),
            &ctx,
        )
        .await;
    assert!(!fg.is_error, "{}", fg.content);
    assert_eq!(fg.content, "waited");
    assert!(!port.requests.lock().unwrap()[1].run_in_background);
}
