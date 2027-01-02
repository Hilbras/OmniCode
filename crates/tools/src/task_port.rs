//! Background task port seam types (specs 0021c, 0020a).

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::contract::ToolUpdate;

/// Task category persisted in task records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskKind {
    #[default]
    Process,
    Agent,
    Question,
}

impl TaskKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskKind::Process => "process",
            TaskKind::Agent => "agent",
            TaskKind::Question => "question",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Pending,
    #[default]
    Running,
    Completed,
    Failed,
    /// Stopped by the user / TaskStop (inline legacy manager).
    Killed,
    /// Stopped by the user / TaskStop (task manager).
    Stopped,
    TimedOut,
}

impl TaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskStatus::Pending => "pending",
            TaskStatus::Running => "running",
            TaskStatus::Completed => "completed",
            TaskStatus::Failed => "failed",
            TaskStatus::Killed => "killed",
            TaskStatus::Stopped => "stopped",
            TaskStatus::TimedOut => "timed_out",
        }
    }

    pub fn is_terminal(self) -> bool {
        !matches!(self, TaskStatus::Pending | TaskStatus::Running)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSnapshot {
    pub task_id: String,
    pub description: String,
    pub pid: u32,
    pub status: TaskStatus,
    pub exit_code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
    #[serde(default)]
    pub kind: TaskKind,
    #[serde(default)]
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    #[serde(default)]
    pub output_path: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub owner_turn: Option<u64>,
    #[serde(default)]
    pub detached: bool,
}

pub type UpdateCallback = Arc<dyn Fn(ToolUpdate) + Send + Sync>;

pub struct TaskSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub description: String,
    pub timeout_ms: Option<u64>,
    pub on_update: Option<UpdateCallback>,
    pub done_tx: Option<tokio::sync::oneshot::Sender<TaskSnapshot>>,
    /// Task category (Process for Bash).
    pub kind: TaskKind,
    /// Owning turn id when started by a prompt turn.
    pub owner_turn: Option<u64>,
    /// Optional explicit output log path (default: manager's tasks dir).
    pub output_path: Option<PathBuf>,
    /// True for background tasks; false for foreground commands.
    pub detached: bool,
    /// Optional Linux sandbox enforcement applied in the child before `exec`.
    pub sandbox_launch: Option<omnicode_sandbox::SandboxLaunch>,
    /// When set, the child gets a cleared environment containing only these
    /// variables (used for broker-proxied, credential-filtered commands).
    pub env: Option<Vec<(String, String)>>,
    /// Keeps a resource (e.g. the per-run egress broker) alive until the
    /// spawned process exits.
    pub keep_alive: Option<Arc<dyn std::any::Any + Send + Sync>>,
}

pub trait TaskPort: Send + Sync {
    fn start(&self, spec: TaskSpec) -> Result<String, String>;
    fn snapshot(&self, task_id: &str) -> Option<TaskSnapshot>;
    fn wait(&self, task_id: &str, timeout_ms: u64) -> Option<TaskSnapshot>;
    fn stop(&self, task_id: &str) -> bool;
    fn list(&self) -> Vec<TaskSnapshot>;
    /// Arm (or clear) a timeout for a running task.
    fn set_timeout(&self, _task_id: &str, _timeout_ms: Option<u64>) {}
    /// Mark a foreground command as moved to the background (auto-background).
    fn mark_detached(&self, _task_id: &str) {}
    /// Mark a task's terminal result as reported (suppresses later notification).
    fn mark_reported(&self, _task_id: &str) {}
    /// Take terminal tasks not yet reported/notified, marking them reported.
    fn take_unreported_terminal(&self) -> Vec<TaskSnapshot> {
        Vec::new()
    }
    /// Stop with a reason (TaskStop); defaults to [`TaskPort::stop`].
    fn stop_with_reason(&self, task_id: &str, _reason: Option<&str>) -> bool {
        self.stop(task_id)
    }
    /// Wait until `task_id` reaches a terminal state, or when `task_id` is
    /// `None`, until any task running at call time finishes. A timeout returns
    /// the still-running snapshots (never an error).
    fn wait_for(&self, timeout_ms: u64, task_id: Option<&str>) -> Vec<TaskSnapshot> {
        let started = Instant::now();
        let deadline = started + Duration::from_millis(timeout_ms);
        if let Some(id) = task_id {
            return match self.wait(id, timeout_ms) {
                Some(snap) => vec![snap],
                None => Vec::new(),
            };
        }
        let watched: Vec<String> = self
            .list()
            .into_iter()
            .filter(|s| !s.status.is_terminal())
            .map(|s| s.task_id)
            .collect();
        if watched.is_empty() {
            return Vec::new();
        }
        loop {
            let finished: Vec<TaskSnapshot> = self
                .list()
                .into_iter()
                .filter(|s| watched.contains(&s.task_id) && s.status.is_terminal())
                .collect();
            if !finished.is_empty() {
                return finished;
            }
            if Instant::now() >= deadline {
                return self
                    .list()
                    .into_iter()
                    .filter(|s| watched.contains(&s.task_id) && !s.status.is_terminal())
                    .collect();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}
