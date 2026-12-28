//! Task registry (`TaskManager`): create/update/stop/list/wait, concurrency
//! cap, keep-alive shutdown, durable store and shared per-session instances.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, OnceLock};

use omnicode_tools::task_port::TaskStatus;

use crate::TaskError;
use crate::limits::{Clock, TERM_GRACE_MS, system_clock};
use crate::process::{EventSink, ManagedTask};
use crate::record::{TaskRecord, TaskStore};

/// Configuration for one TaskManager instance.
#[derive(Clone)]
pub struct TaskManagerConfig {
    pub tasks_dir: PathBuf,
    pub session: String,
    pub agent: String,
    pub max_running_tasks: Option<usize>,
    pub keep_alive_on_exit: bool,
    pub term_grace_ms: u64,
    pub clock: Arc<dyn Clock>,
    pub event_sink: Option<EventSink>,
    pub owner_turn: Option<u64>,
}

impl TaskManagerConfig {
    pub fn new(tasks_dir: impl Into<PathBuf>) -> Self {
        Self {
            tasks_dir: tasks_dir.into(),
            session: String::new(),
            agent: "main".into(),
            max_running_tasks: None,
            keep_alive_on_exit: false,
            term_grace_ms: TERM_GRACE_MS,
            clock: system_clock(),
            event_sink: None,
            owner_turn: None,
        }
    }

    pub fn with_session(mut self, session: impl Into<String>) -> Self {
        self.session = session.into();
        self
    }

    pub fn with_agent(mut self, agent: impl Into<String>) -> Self {
        self.agent = agent.into();
        self
    }

    pub fn with_max_running(mut self, max: Option<usize>) -> Self {
        self.max_running_tasks = max;
        self
    }

    pub fn with_keep_alive(mut self, keep: bool) -> Self {
        self.keep_alive_on_exit = keep;
        self
    }

    pub fn with_grace_ms(mut self, grace_ms: u64) -> Self {
        self.term_grace_ms = grace_ms;
        self
    }

    pub fn with_clock(mut self, clock: Arc<dyn Clock>) -> Self {
        self.clock = clock;
        self
    }

    pub fn with_event_sink(mut self, sink: EventSink) -> Self {
        self.event_sink = Some(sink);
        self
    }

    pub fn with_owner_turn(mut self, turn: Option<u64>) -> Self {
        self.owner_turn = turn;
        self
    }
}

/// Session task registry implementing the tools `TaskPort`.
pub struct TaskManager {
    pub(crate) config: TaskManagerConfig,
    pub(crate) store: Arc<TaskStore>,
    pub(crate) tasks: Mutex<HashMap<String, Arc<ManagedTask>>>,
    pub(crate) next_id: AtomicU64,
}

impl TaskManager {
    /// Open a manager, recovering durable records from previous processes.
    pub fn open(config: TaskManagerConfig) -> Result<Arc<Self>, TaskError> {
        let store = Arc::new(TaskStore::new(&config.tasks_dir)?);
        let recovered = store.recover(config.clock.now_ms())?;
        let mut tasks = HashMap::new();
        let mut max = 0u64;
        for record in recovered {
            if let Some(n) = record
                .id
                .strip_prefix("task-")
                .and_then(|n| n.parse::<u64>().ok())
            {
                max = max.max(n);
            }
            tasks.insert(
                record.id.clone(),
                ManagedTask::restored(record, store.clone(), config.clock.clone()),
            );
        }
        if let Some(sink) = &config.event_sink {
            for record in tasks.values().map(|task| task.record()) {
                if record.status == TaskStatus::Failed
                    && record.error.as_deref() == Some("interrupted (process restarted)")
                {
                    sink(
                        "task_updated",
                        serde_json::json!({
                            "task_id": record.id,
                            "status": "failed",
                            "change": "interrupted",
                            "error": record.error,
                        }),
                    );
                }
            }
        }
        Ok(Arc::new(Self {
            config,
            store,
            tasks: Mutex::new(tasks),
            next_id: AtomicU64::new(max + 1),
        }))
    }

    /// Process-wide shared manager per tasks directory (SDK turns reuse it so
    /// background tasks survive across prompt turns); the first call's config
    /// (session, event sink) is retained.
    pub fn shared(config: TaskManagerConfig) -> Arc<Self> {
        static MANAGERS: OnceLock<Mutex<HashMap<String, Arc<TaskManager>>>> = OnceLock::new();
        let map = MANAGERS.get_or_init(|| Mutex::new(HashMap::new()));
        let key = config.tasks_dir.display().to_string();
        let mut guard = map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = guard.get(&key) {
            return existing.clone();
        }
        let manager = Self::open(config).unwrap_or_else(|_| {
            // Degrade to an in-memory-only manager pointed at a temp dir if
            // the store could not be opened.
            let fallback =
                std::env::temp_dir().join(format!("omnicode-tasks-{}", std::process::id()));
            let mut cfg = TaskManagerConfig::new(fallback);
            cfg.session = "unknown".into();
            Self::open(cfg).expect("fallback task manager")
        });
        guard.insert(key, manager.clone());
        manager
    }

    pub fn config(&self) -> &TaskManagerConfig {
        &self.config
    }

    pub fn store(&self) -> &Arc<TaskStore> {
        &self.store
    }

    pub(crate) fn running_count(tasks: &HashMap<String, Arc<ManagedTask>>) -> usize {
        tasks.values().filter(|task| !task.is_terminal()).count()
    }

    /// List durable records (sorted by start time then id), optionally only
    /// active tasks, capped at `limit`.
    pub fn records(&self, active_only: bool, limit: usize) -> Vec<TaskRecord> {
        let mut records: Vec<TaskRecord> = self
            .tasks
            .lock()
            .map(|tasks| tasks.values().map(|task| task.record()).collect())
            .unwrap_or_default();
        if active_only {
            records.retain(|record| !record.status.is_terminal());
        }
        records.sort_by(|a, b| {
            a.started_at
                .cmp(&b.started_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        records.truncate(limit);
        records
    }

    pub fn record(&self, task_id: &str) -> Option<TaskRecord> {
        self.tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(task_id).map(|task| task.record()))
    }

    pub fn mark_detached(&self, task_id: &str) {
        if let Some(task) = self
            .tasks
            .lock()
            .ok()
            .and_then(|tasks| tasks.get(task_id).cloned())
        {
            task.mark_detached();
        }
    }

    /// Active task count (pending + running).
    pub fn active_count(&self) -> usize {
        self.tasks
            .lock()
            .map(|tasks| Self::running_count(&tasks))
            .unwrap_or(0)
    }

    /// Stop every still-running task when the session closes unless
    /// `keep_alive_on_exit` is set.
    pub fn shutdown(&self) {
        if self.config.keep_alive_on_exit {
            return;
        }
        let tasks: Vec<Arc<ManagedTask>> = self
            .tasks
            .lock()
            .map(|tasks| tasks.values().cloned().collect())
            .unwrap_or_default();
        for task in tasks {
            if !task.is_terminal() {
                task.stop(Some("Session closed"));
            }
        }
    }

    /// Remove terminal tasks from the in-memory registry (records stay on disk).
    pub fn cleanup_terminal(&self) {
        if let Ok(mut tasks) = self.tasks.lock() {
            tasks.retain(|_, task| !task.is_terminal());
        }
    }
}

impl std::fmt::Debug for TaskManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TaskManager")
            .field("tasks_dir", &self.config.tasks_dir)
            .field("session", &self.config.session)
            .finish_non_exhaustive()
    }
}
