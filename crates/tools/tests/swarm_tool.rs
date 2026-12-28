//! `AgentSwarm` builtin tool tests: validation, execution requests, result XML,
//! events, concurrency cap and timeout mapping (spec 0038b).

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use omnicode_tools::builtins::registry;
use omnicode_tools::{
    SubagentInfo, SubagentOutcome, SubagentPort, SubagentRequest, SubagentStopResult, SwarmPort,
    Tool, ToolContext,
};
use serde_json::{Value, json};

#[derive(Default)]
struct FakeSwarmPort {
    entered: Mutex<u32>,
    events: Mutex<Vec<(String, Value)>>,
}

impl SwarmPort for FakeSwarmPort {
    fn enter_tool_mode(&self) -> Result<(), String> {
        *self.entered.lock().unwrap() += 1;
        Ok(())
    }

    fn record_event(&self, kind: &str, payload: Value) -> Result<(), String> {
        self.events
            .lock()
            .unwrap()
            .push((kind.to_string(), payload));
        Ok(())
    }
}

#[derive(Default)]
struct FakeSwarmSubagentPort {
    requests: Mutex<Vec<SubagentRequest>>,
    active: AtomicU64,
    max_active: AtomicU64,
    hold_ms: u64,
    fail_prompt: Option<&'static str>,
}

impl FakeSwarmSubagentPort {
    fn new() -> Self {
        Self {
            hold_ms: 0,
            ..Self::default()
        }
    }

    fn with_hold(ms: u64) -> Self {
        Self {
            hold_ms: ms,
            ..Self::default()
        }
    }

    fn outcome(id: String, result: String) -> SubagentOutcome {
        SubagentOutcome {
            agent_id: id,
            subagent_type: "coder".into(),
            description: "swarm child".into(),
            provider: "p".into(),
            model: "m".into(),
            status: "completed".into(),
            resumed: false,
            result,
            role: "leaf".into(),
            depth: 1,
        }
    }
}

#[async_trait]
impl SubagentPort for FakeSwarmSubagentPort {
    async fn spawn(&self, request: SubagentRequest) -> Result<SubagentOutcome, String> {
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_active.fetch_max(active, Ordering::SeqCst);
        self.requests.lock().unwrap().push(request.clone());
        if self.hold_ms > 0 {
            tokio::time::sleep(Duration::from_millis(self.hold_ms)).await;
        }
        self.active.fetch_sub(1, Ordering::SeqCst);
        if self
            .fail_prompt
            .is_some_and(|needle| request.prompt.contains(needle))
        {
            return Err("subagent timeout after 5 ms".into());
        }
        let id = request
            .resume
            .clone()
            .unwrap_or_else(|| format!("agent-{}", request.swarm_index.unwrap_or(0)));
        match request.resume {
            Some(_) => Ok(Self::outcome(id, "resumed result".into())),
            None => Ok(Self::outcome(id, format!("result for {}", request.prompt))),
        }
    }

    async fn list(&self) -> Result<Vec<SubagentInfo>, String> {
        Ok(Vec::new())
    }

    async fn steer(&self, _: &str, _: &str) -> Result<SubagentInfo, String> {
        Ok(SubagentInfo::default())
    }

    async fn stop(&self, _: &str) -> Result<SubagentStopResult, String> {
        Ok(SubagentStopResult::default())
    }
}

fn tool() -> Arc<dyn Tool> {
    registry().resolve("AgentSwarm").unwrap().tool.clone()
}

fn context(port: Arc<dyn SubagentPort>, swarm: Arc<dyn SwarmPort>) -> ToolContext {
    ToolContext::new("/tmp")
        .with_subagent_port(port)
        .with_swarm_port(swarm)
}

#[tokio::test]
async fn executes_template_swarm_with_metadata_events_and_xml() {
    let port = Arc::new(FakeSwarmSubagentPort::new());
    let swarm = Arc::new(FakeSwarmPort::default());
    let mut ctx = context(port.clone(), swarm.clone());
    ctx.tool_call_id = "call_swarm".into();
    ctx.facts.insert("swarm_timeout_ms".into(), json!(60000));
    let result = tool()
        .execute(
            json!({
                "description": "Review files",
                "prompt_template": "Review {{item}}",
                "items": ["src/a.ts", "src/b.ts"],
                "subagent_type": "explore",
                "model": "fast"
            }),
            &ctx,
        )
        .await;
    assert!(!result.is_error, "{}", result.content);
    assert_eq!(result.metadata.as_ref().unwrap()["completed"], 2);
    let expected = [
        "<agent_swarm_result>",
        "<summary>completed: 2</summary>",
        "<subagent agent_id=\"agent-1\" item=\"src/a.ts\" outcome=\"completed\">result for Review src/a.ts</subagent>",
        "<subagent agent_id=\"agent-2\" item=\"src/b.ts\" outcome=\"completed\">result for Review src/b.ts</subagent>",
        "</agent_swarm_result>",
    ]
    .join("\n");
    assert_eq!(result.content, expected);

    let requests = port.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for (idx, request) in requests.iter().enumerate() {
        assert_eq!(request.parent_tool_call_id.as_deref(), Some("call_swarm"));
        assert_eq!(request.swarm_index, Some(idx as u32 + 1));
        assert_eq!(
            request.swarm_item.as_deref(),
            Some(if idx == 0 { "src/a.ts" } else { "src/b.ts" })
        );
        assert_eq!(request.timeout_ms, Some(60000));
        assert_eq!(request.subagent_type.as_deref(), Some("explore"));
        assert_eq!(request.model.as_deref(), Some("fast"));
        assert!(!request.run_in_background);
        assert_eq!(
            request.description,
            format!("Review files #{} (explore)", idx + 1)
        );
    }
    assert_eq!(*swarm.entered.lock().unwrap(), 1);
    let events = swarm.events.lock().unwrap();
    assert_eq!(events[0].0, "swarm_started");
    assert_eq!(events[0].1["total"], 2);
    assert!(
        events
            .iter()
            .any(|(k, v)| k == "swarm_item" && v["state"] == "completed")
    );
    assert_eq!(events.last().unwrap().0, "swarm_completed");
    assert_eq!(events.last().unwrap().1["completed"], 2);
}

#[tokio::test]
async fn resume_tasks_launch_first_and_resume_hint_renders() {
    let port = Arc::new(FakeSwarmSubagentPort::new());
    let swarm = Arc::new(FakeSwarmPort::default());
    let mut ctx = context(port.clone(), swarm.clone());
    ctx.tool_call_id = "call_resume".into();
    let result = tool()
        .execute(
            json!({
                "description": "Resume work",
                "resume_agent_ids": {"agent-old": "continue"},
                "prompt_template": "Review {{item}}",
                "items": ["src/a.ts"]
            }),
            &ctx,
        )
        .await;
    assert!(!result.is_error, "{}", result.content);
    let requests = port.requests.lock().unwrap();
    let resumed = requests
        .iter()
        .find(|request| request.resume.is_some())
        .expect("resume request");
    assert_eq!(resumed.resume.as_deref(), Some("agent-old"));
    assert_eq!(resumed.prompt, "continue");
    assert_eq!(resumed.swarm_index, Some(1));
    assert_eq!(resumed.description, "Resume work #1 (subagent)");
    let spawned = requests.iter().find(|r| r.resume.is_none()).unwrap();
    assert_eq!(spawned.swarm_index, Some(2));
    let output = result.content;
    assert!(
        output.contains("<summary>completed: 2</summary>"),
        "{output}"
    );
    assert!(
        output.contains("mode=\"resume\" agent_id=\"agent-old\""),
        "{output}"
    );
}

#[tokio::test]
async fn timeout_error_maps_to_subagent_timed_out_failed_row() {
    let port = Arc::new(FakeSwarmSubagentPort {
        fail_prompt: Some("timeout me"),
        ..FakeSwarmSubagentPort::default()
    });
    let swarm = Arc::new(FakeSwarmPort::default());
    let mut ctx = context(port.clone(), swarm);
    ctx.tool_call_id = "call_timeout".into();
    let result = tool()
        .execute(
            json!({
                "description": "Timeout test",
                "prompt_template": "{{item}}",
                "items": ["timeout me", "fine"]
            }),
            &ctx,
        )
        .await;
    assert!(!result.is_error, "{}", result.content);
    assert!(
        result
            .content
            .contains("outcome=\"failed\">Subagent timed out."),
        "{}",
        result.content
    );
    assert!(
        result.content.contains("<resume_hint>"),
        "{}",
        result.content
    );
    assert_eq!(result.metadata.as_ref().unwrap()["failed"], 1);
}

#[tokio::test]
async fn concurrency_cap_is_enforced() {
    let port = Arc::new(FakeSwarmSubagentPort::with_hold(60));
    let swarm = Arc::new(FakeSwarmPort::default());
    let mut ctx = context(port.clone(), swarm);
    ctx.tool_call_id = "call_cap".into();
    ctx.facts.insert("swarm_max_concurrency".into(), json!(2));
    let result = tool()
        .execute(
            json!({
                "description": "Concurrency cap",
                "prompt_template": "{{item}}",
                "items": ["a", "b", "c", "d"]
            }),
            &ctx,
        )
        .await;
    assert!(!result.is_error, "{}", result.content);
    assert_eq!(port.requests.lock().unwrap().len(), 4);
    assert_eq!(port.max_active.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn validation_errors_return_before_any_spawn() {
    let port = Arc::new(FakeSwarmSubagentPort::new());
    let swarm = Arc::new(FakeSwarmPort::default());
    let mut ctx = context(port.clone(), swarm.clone());
    ctx.tool_call_id = "call_bad".into();
    let result = tool()
        .execute(
            json!({
                "description": "Bad swarm",
                "prompt_template": "No placeholder",
                "items": ["a", "b"]
            }),
            &ctx,
        )
        .await;
    assert!(result.is_error);
    assert!(result.content.contains("{{item}}"), "{}", result.content);
    assert!(port.requests.lock().unwrap().is_empty());
    assert_eq!(*swarm.entered.lock().unwrap(), 0);
}
