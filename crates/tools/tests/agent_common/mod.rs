//! Shared fake subagent port and helpers for Agent tool tests.
#![allow(dead_code)]

//! Batch delegation, schema correction retry, group buckets, images/limits
//! and live-control `Agent` tests (spec 0019c).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use omnicode_tools::builtins::registry;
use omnicode_tools::{
    SubagentInfo, SubagentOutcome, SubagentPort, SubagentRequest, SubagentStopResult, Tool,
    ToolContext,
};
use serde_json::{Value, json};

pub struct FakeBatchPort {
    pub requests: Mutex<Vec<SubagentRequest>>,
    pub responses: Mutex<VecDeque<Result<SubagentOutcome, String>>>,
    pub infos: Mutex<Vec<SubagentInfo>>,
    pub steers: Mutex<Vec<(String, String)>>,
    pub stop_result: Mutex<Option<SubagentStopResult>>,
    pub counter: AtomicU64,
}

impl Default for FakeBatchPort {
    fn default() -> Self {
        Self {
            requests: Mutex::new(Vec::new()),
            responses: Mutex::new(VecDeque::new()),
            infos: Mutex::new(Vec::new()),
            steers: Mutex::new(Vec::new()),
            stop_result: Mutex::new(None),
            counter: AtomicU64::new(1),
        }
    }
}

impl FakeBatchPort {
    pub fn outcome(id: &str, result: &str, status: &str) -> SubagentOutcome {
        SubagentOutcome {
            agent_id: id.into(),
            subagent_type: "coder".into(),
            description: "fake task result".into(),
            provider: "p".into(),
            model: "m".into(),
            status: status.into(),
            resumed: false,
            result: result.into(),
            role: "leaf".into(),
            depth: 1,
        }
    }
}

#[async_trait]
impl SubagentPort for FakeBatchPort {
    async fn spawn(&self, request: SubagentRequest) -> Result<SubagentOutcome, String> {
        self.requests.lock().unwrap().push(request.clone());
        // Scripted reactions keyed by prompt/resume for deterministic tests.
        if request.resume.is_some() {
            let resumed_id = request.resume.clone().unwrap();
            if resumed_id == "agent-1"
                && request
                    .prompt
                    .contains("rejected by the output contract validator")
            {
                return Ok(Self::outcome(&resumed_id, "{\"ok\": true}", "completed"));
            }
            if resumed_id == "agent-3" {
                return Ok(Self::outcome(
                    &resumed_id,
                    "{\"ok\": \"still\"}",
                    "completed",
                ));
            }
            if let Some(mut next) = self.responses.lock().unwrap().pop_front() {
                if let Ok(outcome) = &mut next {
                    outcome.resumed = true;
                }
                return next;
            }
            return Ok(Self::outcome(&resumed_id, "{\"ok\": true}", "completed"));
        }
        if request.prompt.contains("goal one") {
            return Ok(Self::outcome("agent-1", "not json", "completed"));
        }
        if request.prompt.contains("goal two") {
            return Ok(Self::outcome("agent-2", "{\"ok\": false}", "completed"));
        }
        if request.prompt.contains("goal three") {
            return Ok(Self::outcome("agent-3", "{\"ok\": \"nope\"}", "completed"));
        }
        if let Some(next) = self.responses.lock().unwrap().pop_front() {
            return next;
        }
        let id = format!("agent-{}", self.counter.fetch_add(1, Ordering::SeqCst));
        Ok(Self::outcome(&id, "generated", "completed"))
    }

    async fn list(&self) -> Result<Vec<SubagentInfo>, String> {
        Ok(self.infos.lock().unwrap().clone())
    }

    async fn steer(&self, agent_id: &str, message: &str) -> Result<SubagentInfo, String> {
        self.steers
            .lock()
            .unwrap()
            .push((agent_id.to_string(), message.to_string()));
        Ok(SubagentInfo {
            agent_id: agent_id.into(),
            status: "running".into(),
            progress: format!("steer queued: {message}"),
            ..SubagentInfo::default()
        })
    }

    async fn stop(&self, agent_id: &str) -> Result<SubagentStopResult, String> {
        if let Some(result) = self.stop_result.lock().unwrap().clone() {
            return Ok(result);
        }
        Ok(SubagentStopResult {
            info: SubagentInfo {
                agent_id: agent_id.into(),
                status: "stopped".into(),
                ..SubagentInfo::default()
            },
            result: "partial work".into(),
            stopped: true,
        })
    }
}

pub fn tool() -> Arc<dyn Tool> {
    registry().resolve("Agent").unwrap().tool.clone()
}

pub fn context(port: Arc<dyn SubagentPort>) -> ToolContext {
    ToolContext::new("/tmp").with_subagent_port(port)
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "required": ["ok"],
        "properties": {"ok": {"type": "boolean"}},
        "additionalProperties": false
    })
}
