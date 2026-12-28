//! `Agent` tool contract tests (spec 0019b).

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use omnicode_tools::builtins::registry;
use omnicode_tools::{
    SideEffect, SubagentOutcome, SubagentPort, SubagentRequest, Tool, ToolContext,
};

#[derive(Default)]
struct FakePort {
    requests: Mutex<Vec<SubagentRequest>>,
}

#[async_trait]
impl SubagentPort for FakePort {
    async fn spawn(&self, request: SubagentRequest) -> Result<SubagentOutcome, String> {
        self.requests.lock().unwrap().push(request.clone());
        Ok(SubagentOutcome {
            agent_id: "agent-7".into(),
            subagent_type: request.subagent_type.unwrap_or_else(|| "coder".into()),
            description: request.description,
            provider: "p".into(),
            model: "m".into(),
            status: if request.run_in_background {
                "background".into()
            } else {
                "completed".into()
            },
            resumed: request.resume.is_some(),
            result: if request.run_in_background {
                String::new()
            } else {
                "handoff text".into()
            },
            role: "leaf".into(),
            depth: 1,
        })
    }
}

fn context(port: Option<Arc<dyn SubagentPort>>) -> ToolContext {
    let mut ctx = ToolContext::new("/tmp");
    if let Some(port) = port {
        ctx = ctx.with_subagent_port(port);
    }
    ctx
}

fn agent_tool() -> Arc<dyn Tool> {
    registry().resolve("Agent").unwrap().tool.clone()
}

#[test]
fn registered_with_schema_and_metadata() {
    let registry = registry();
    let entry = registry.resolve("Agent").expect("Agent tool registered");
    assert!(!entry.meta.read_only);
    assert_eq!(entry.meta.side_effect, SideEffect::External);
    let props = entry.meta.parameters["properties"].as_object().unwrap();
    for key in [
        "prompt",
        "description",
        "subagent_type",
        "resume",
        "run_in_background",
        "model",
    ] {
        assert!(props.contains_key(key), "missing parameter {key}");
    }
    assert!(
        props["action"]["enum"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "list")
    );
    assert!(props.contains_key("tasks"));
    assert!(props.contains_key("subagent_id"));
}

#[tokio::test]
async fn validates_arguments_before_calling_port() {
    let port = Arc::new(FakePort::default());
    let ctx = context(Some(port.clone()));
    let tool = agent_tool();
    let cases = [
        (
            serde_json::json!({"description": "three word desc"}),
            "missing 'prompt'",
        ),
        (
            serde_json::json!({"prompt": "  ", "description": "three word desc"}),
            "prompt must not be empty",
        ),
        (
            serde_json::json!({"prompt": "x", "description": "too short"}),
            "3-5 words",
        ),
        (
            serde_json::json!({"prompt": "x", "description": "one two three four five six"}),
            "3-5 words",
        ),
        (
            serde_json::json!({
                "prompt": "x", "description": "three word desc",
                "resume": "agent-1", "model": "fast"
            }),
            "resume cannot be combined",
        ),
        (
            serde_json::json!({
                "prompt": "x", "description": "three word desc",
                "resume": "agent-1", "subagent_type": "coder"
            }),
            "resume cannot be combined",
        ),
    ];
    for (args, needle) in cases {
        let result = tool.execute(args, &ctx).await;
        assert!(result.is_error, "expected error for {needle}");
        assert!(result.content.contains(needle), "{}", result.content);
    }
    assert!(port.requests.lock().unwrap().is_empty());
    // Without a host port the tool fails closed.
    let none = tool
        .execute(
            serde_json::json!({"prompt": "x", "description": "three word desc"}),
            &context(None),
        )
        .await;
    assert!(none.is_error);
    assert!(none.content.contains("not available"));
}

#[tokio::test]
async fn forwards_request_and_formats_outcomes() {
    let port = Arc::new(FakePort::default());
    let ctx = context(Some(port.clone()));
    let tool = agent_tool();
    let result = tool
        .execute(
            serde_json::json!({
                "prompt": "do the task",
                "description": "four word task"
            }),
            &ctx,
        )
        .await;
    assert!(!result.is_error, "{}", result.content);
    assert_eq!(result.content, "handoff text");
    assert_eq!(result.output.as_ref().unwrap()["agent_id"], "agent-7");
    assert_eq!(result.output.as_ref().unwrap()["subagent_type"], "coder");
    assert_eq!(result.metadata.as_ref().unwrap()["status"], "completed");
    {
        let requests = port.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0].prompt, "do the task");
        assert_eq!(requests[0].subagent_type, None);
        assert!(!requests[0].run_in_background);
    }

    let bg = tool
        .execute(
            serde_json::json!({
                "prompt": "later",
                "description": "background task run",
                "subagent_type": "explore",
                "run_in_background": true,
                "model": "fast"
            }),
            &ctx,
        )
        .await;
    assert!(!bg.is_error, "{}", bg.content);
    assert!(bg.content.contains("background"), "{}", bg.content);
    assert_eq!(bg.metadata.as_ref().unwrap()["status"], "background");
    {
        let requests = port.requests.lock().unwrap();
        assert_eq!(requests[1].subagent_type.as_deref(), Some("explore"));
        assert_eq!(requests[1].model.as_deref(), Some("fast"));
        assert!(requests[1].run_in_background);
    }

    let resumed = tool
        .execute(
            serde_json::json!({
                "prompt": "continue",
                "description": "resumed agent run",
                "resume": "agent-7"
            }),
            &ctx,
        )
        .await;
    assert!(!resumed.is_error, "{}", resumed.content);
    assert_eq!(resumed.output.as_ref().unwrap()["resumed"], true);
    let requests = port.requests.lock().unwrap();
    assert_eq!(requests[2].resume.as_deref(), Some("agent-7"));
    assert_eq!(requests[2].subagent_type, None);
    assert_eq!(requests[2].model, None);
}
