//! Durable task records and per-session JSON store `tasks/<id>.json`.

use std::path::{Path, PathBuf};

use omnicode_tools::task_port::{TaskKind, TaskStatus};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::TaskError;

/// One durable background task record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct TaskRecord {
    pub id: String,
    #[serde(default)]
    pub session: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub kind: TaskKind,
    #[serde(default)]
    pub status: TaskStatus,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    #[serde(default)]
    pub exit_code: Option<i32>,
    #[serde(default)]
    pub output_path: Option<String>,
    #[serde(default)]
    pub command: Option<String>,
    #[serde(default)]
    pub detached: bool,
    #[serde(default)]
    pub owner_turn: Option<u64>,
    #[serde(default)]
    pub error: Option<String>,
    /// Whether the terminal result was already reported (WaitFor/TaskStop or notification).
    #[serde(default)]
    pub reported: bool,
}

/// Per-session durable task store rooted at `<session_dir>/tasks`.
#[derive(Debug, Clone)]
pub struct TaskStore {
    dir: PathBuf,
}

impl TaskStore {
    pub fn new(dir: impl Into<PathBuf>) -> Result<Self, TaskError> {
        let dir = dir.into();
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    pub fn record_path(&self, task_id: &str) -> PathBuf {
        self.dir.join(format!("{task_id}.json"))
    }

    pub fn log_path(&self, task_id: &str) -> PathBuf {
        self.dir.join(format!("{task_id}.log"))
    }

    pub fn save(&self, record: &TaskRecord) -> Result<(), TaskError> {
        let path = self.record_path(&record.id);
        let tmp = self.dir.join(format!(".{}.json.tmp", record.id));
        let json = serde_json::to_vec_pretty(record)?;
        std::fs::write(&tmp, json)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn load(&self, task_id: &str) -> Result<Option<TaskRecord>, TaskError> {
        let path = self.record_path(task_id);
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path)?;
        let record: TaskRecord = serde_json::from_str(&text)?;
        Ok(Some(record))
    }

    pub fn list(&self) -> Result<Vec<TaskRecord>, TaskError> {
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            if path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
            {
                continue;
            }
            let text = std::fs::read_to_string(&path)?;
            match serde_json::from_str::<TaskRecord>(&text) {
                Ok(record) => out.push(record),
                Err(_) => continue,
            }
        }
        out.sort_by(|a, b| {
            a.started_at
                .cmp(&b.started_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(out)
    }

    /// Load every record; non-terminal tasks from a previous process are
    /// marked failed/interrupted and saved back.
    pub fn recover(&self, now_ms: i64) -> Result<Vec<TaskRecord>, TaskError> {
        let mut records = self.list()?;
        for record in &mut records {
            if !record.status.is_terminal() {
                record.status = TaskStatus::Failed;
                record.ended_at = Some(now_ms);
                record.error = Some("interrupted (process restarted)".into());
                self.save(record)?;
            }
        }
        Ok(records)
    }

    pub fn remove(&self, task_id: &str) -> Result<(), TaskError> {
        let path = self.record_path(task_id);
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn node_store_roundtrip_and_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let store = TaskStore::new(dir.path().join("tasks")).unwrap();
        let mut running = TaskRecord {
            id: "task-1".into(),
            session: "s-1".into(),
            agent: "main".into(),
            kind: TaskKind::Process,
            status: TaskStatus::Running,
            description: "sleeper".into(),
            started_at: 100,
            ended_at: None,
            exit_code: None,
            output_path: Some(store.log_path("task-1").display().to_string()),
            command: Some("sleep 30".into()),
            detached: true,
            owner_turn: Some(2),
            error: None,
            reported: false,
        };
        let done = TaskRecord {
            id: "task-2".into(),
            status: TaskStatus::Completed,
            exit_code: Some(0),
            ended_at: Some(200),
            ..running.clone()
        };
        running.description = "running".into();
        store.save(&running).unwrap();
        store.save(&done).unwrap();
        let loaded = store.load("task-1").unwrap().unwrap();
        assert_eq!(loaded, running);
        assert_eq!(store.list().unwrap().len(), 2);
        let recovered = store.recover(999).unwrap();
        let t1 = recovered.iter().find(|r| r.id == "task-1").unwrap();
        assert_eq!(t1.status, TaskStatus::Failed);
        assert_eq!(t1.ended_at, Some(999));
        assert!(t1.error.as_deref().unwrap().contains("interrupted"));
        let t2 = recovered.iter().find(|r| r.id == "task-2").unwrap();
        assert_eq!(t2.status, TaskStatus::Completed);
        assert_eq!(
            store.load("task-1").unwrap().unwrap().status,
            TaskStatus::Failed
        );
    }
}
