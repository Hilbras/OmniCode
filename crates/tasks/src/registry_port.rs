//! `TaskPort` implementation for `TaskManager` (spec 0020a/b).

use std::sync::atomic::Ordering;

use omnicode_tools::task_port::{TaskPort, TaskSnapshot, TaskSpec, TaskStatus};

use crate::process::ManagedTask;
use crate::process_io::command_string;
use crate::record::TaskRecord;
use crate::registry::TaskManager;

impl TaskPort for TaskManager {
    fn start(&self, spec: TaskSpec) -> Result<String, String> {
        let id = format!("task-{}", self.next_id.fetch_add(1, Ordering::SeqCst));
        let output_path = spec
            .output_path
            .clone()
            .unwrap_or_else(|| self.store.log_path(&id));
        let command = Some(command_string(&spec));
        let mut tasks = self
            .tasks
            .lock()
            .map_err(|e| format!("task registry lock poisoned: {e}"))?;
        if let Some(max) = self.config.max_running_tasks
            && Self::running_count(&tasks) >= max
        {
            return Err(format!(
                "max_running_tasks limit reached ({max}); wait for a running task to finish"
            ));
        }
        let record = TaskRecord {
            id: id.clone(),
            session: self.config.session.clone(),
            agent: self.config.agent.clone(),
            kind: spec.kind,
            status: TaskStatus::Running,
            description: spec.description.clone(),
            started_at: self.config.clock.now_ms(),
            ended_at: None,
            exit_code: None,
            output_path: Some(output_path.display().to_string()),
            command,
            detached: spec.detached,
            owner_turn: spec.owner_turn.or(self.config.owner_turn),
            error: None,
            reported: false,
        };
        match ManagedTask::spawn(
            record.clone(),
            self.store.clone(),
            self.config.event_sink.clone(),
            spec,
            self.config.clock.clone(),
            self.config.term_grace_ms,
        ) {
            Ok(task) => {
                tasks.insert(id.clone(), task);
                Ok(id)
            }
            Err((failed, error)) => {
                tasks.insert(
                    id.clone(),
                    ManagedTask::restored(failed, self.store.clone(), self.config.clock.clone()),
                );
                Err(error)
            }
        }
    }

    fn snapshot(&self, task_id: &str) -> Option<TaskSnapshot> {
        self.tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(task_id).map(|task| task.snapshot()))
    }

    fn wait(&self, task_id: &str, timeout_ms: u64) -> Option<TaskSnapshot> {
        let task = self
            .tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(task_id).cloned())?;
        Some(task.wait(timeout_ms))
    }

    fn stop(&self, task_id: &str) -> bool {
        self.stop_with_reason(task_id, None)
    }

    fn stop_with_reason(&self, task_id: &str, reason: Option<&str>) -> bool {
        let Some(task) = self
            .tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(task_id).cloned())
        else {
            return false;
        };
        task.stop(reason)
    }

    fn list(&self) -> Vec<TaskSnapshot> {
        let mut out: Vec<TaskSnapshot> = self
            .tasks
            .lock()
            .map(|tasks| tasks.values().map(|task| task.snapshot()).collect())
            .unwrap_or_default();
        out.sort_by(|a, b| a.task_id.cmp(&b.task_id));
        out
    }

    fn mark_detached(&self, task_id: &str) {
        if let Some(task) = self
            .tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(task_id).cloned())
        {
            task.mark_detached();
        }
    }

    fn mark_reported(&self, task_id: &str) {
        if let Some(task) = self
            .tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(task_id).cloned())
        {
            task.mark_reported();
        }
    }

    fn take_unreported_terminal(&self) -> Vec<TaskSnapshot> {
        let mut out = Vec::new();
        if let Ok(tasks) = self.tasks.lock() {
            for task in tasks.values() {
                if task.take_unreported_terminal() {
                    out.push(task.snapshot());
                }
            }
        }
        out.sort_by(|a, b| {
            a.started_at
                .cmp(&b.started_at)
                .then_with(|| a.task_id.cmp(&b.task_id))
        });
        out
    }

    fn set_timeout(&self, task_id: &str, timeout_ms: Option<u64>) {
        if let Some(task) = self
            .tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(task_id).cloned())
        {
            task.set_timeout(timeout_ms);
        }
    }

    fn wait_for(&self, timeout_ms: u64, task_id: Option<&str>) -> Vec<TaskSnapshot> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);
        if let Some(id) = task_id {
            return match self.wait(id, timeout_ms) {
                Some(snap) => vec![snap],
                None => Vec::new(),
            };
        }
        let watched: Vec<String> = self
            .list()
            .into_iter()
            .filter(|snap| !snap.status.is_terminal())
            .map(|snap| snap.task_id)
            .collect();
        if watched.is_empty() {
            return Vec::new();
        }
        loop {
            let finished: Vec<TaskSnapshot> = self
                .list()
                .into_iter()
                .filter(|snap| watched.contains(&snap.task_id) && snap.status.is_terminal())
                .collect();
            if !finished.is_empty() {
                return finished;
            }
            if std::time::Instant::now() >= deadline {
                return self
                    .list()
                    .into_iter()
                    .filter(|snap| watched.contains(&snap.task_id) && !snap.status.is_terminal())
                    .collect();
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}
