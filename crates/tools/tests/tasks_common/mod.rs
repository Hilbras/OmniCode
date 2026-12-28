//! Shared fake TaskPort and helpers for tool task tests.
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use omnicode_tools::builtins::registry;
use omnicode_tools::contract::ToolContext;
use omnicode_tools::{TaskKind, TaskPort, TaskSnapshot, TaskSpec, TaskStatus, Tool};

#[derive(Default)]
pub struct FakeTaskPort {
    pub snapshots: Mutex<Vec<TaskSnapshot>>,
    pub stop_reasons: Mutex<Vec<(String, Option<String>)>>,
    pub wait_result: Mutex<Option<Vec<TaskSnapshot>>>,
    pub wait_calls: Mutex<Vec<(u64, Option<String>)>>,
    pub reported: Mutex<Vec<String>>,
}

impl FakeTaskPort {
    pub fn with(snapshots: Vec<TaskSnapshot>) -> Arc<Self> {
        Arc::new(Self {
            snapshots: Mutex::new(snapshots),
            ..Self::default()
        })
    }
    pub fn set_wait_result(&self, snapshots: Vec<TaskSnapshot>) {
        *self.wait_result.lock().unwrap() = Some(snapshots);
    }
}

#[async_trait]
impl TaskPort for FakeTaskPort {
    fn start(&self, _spec: TaskSpec) -> Result<String, String> {
        Err("not used".into())
    }
    fn snapshot(&self, task_id: &str) -> Option<TaskSnapshot> {
        self.snapshots
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.task_id == task_id)
            .cloned()
    }
    fn wait(&self, task_id: &str, _timeout_ms: u64) -> Option<TaskSnapshot> {
        self.snapshot(task_id)
    }
    fn stop(&self, task_id: &str) -> bool {
        self.stop_with_reason(task_id, None)
    }
    fn stop_with_reason(&self, task_id: &str, reason: Option<&str>) -> bool {
        self.stop_reasons
            .lock()
            .unwrap()
            .push((task_id.to_string(), reason.map(str::to_string)));
        let mut snapshots = self.snapshots.lock().unwrap();
        if let Some(snapshot) = snapshots.iter_mut().find(|s| s.task_id == task_id) {
            if !snapshot.status.is_terminal() {
                snapshot.status = TaskStatus::Stopped;
            }
            true
        } else {
            false
        }
    }
    fn list(&self) -> Vec<TaskSnapshot> {
        self.snapshots.lock().unwrap().clone()
    }
    fn mark_reported(&self, task_id: &str) {
        self.reported.lock().unwrap().push(task_id.to_string());
    }
    fn wait_for(&self, timeout_ms: u64, task_id: Option<&str>) -> Vec<TaskSnapshot> {
        self.wait_calls
            .lock()
            .unwrap()
            .push((timeout_ms, task_id.map(str::to_string)));
        if let Some(result) = self.wait_result.lock().unwrap().clone() {
            return result;
        }
        Vec::new()
    }
}

pub fn snap(
    id: &str,
    status: TaskStatus,
    description: &str,
    output_path: Option<String>,
) -> TaskSnapshot {
    TaskSnapshot {
        task_id: id.into(),
        description: description.into(),
        pid: 123,
        status,
        exit_code: status.is_terminal().then_some(0),
        stdout: String::new(),
        stderr: String::new(),
        kind: TaskKind::Process,
        started_at: 1_000,
        ended_at: status.is_terminal().then_some(2_250),
        output_path,
        command: Some(format!("echo {id}")),
        owner_turn: Some(1),
        detached: true,
    }
}

pub fn ctx_with(port: Arc<dyn TaskPort>) -> ToolContext {
    ToolContext::new("/tmp").with_task_port(port)
}

pub fn tool(name: &str) -> Arc<dyn Tool> {
    registry().resolve(name).unwrap().tool.clone()
}

pub fn as_text(result: &omnicode_tools::ToolResult) -> String {
    result.content.clone()
}
