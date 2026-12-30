//! Process supervision: closed stdin, log tee + bounded preview, process
//! group, SIGTERM → grace → SIGKILL, injectable-clock timeouts and records.

use std::fs::File;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::limits::{Clock, TERM_GRACE_MS, TIMEOUT_POLL_MS, deadline_expired};
use crate::process_io::{kill_group, spawn_reader};
use crate::record::{TaskRecord, TaskStore};
use omnicode_tools::contract::UpdateKind;
use omnicode_tools::task_port::{TaskSnapshot, TaskSpec, TaskStatus};

pub type EventSink = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>;

pub(crate) struct ProcInner {
    pub(crate) stdout: Mutex<String>,
    pub(crate) stderr: Mutex<String>,
    done: Mutex<bool>,
    cv: Condvar,
    timed_out: AtomicBool,
    stop_requested: AtomicBool,
    stop_reason: Mutex<Option<String>>,
    timeout_generation: AtomicU64,
}

/// A supervised process or restored task row with durable record updates.
pub struct ManagedTask {
    record: Mutex<TaskRecord>,
    store: Arc<TaskStore>,
    pub(crate) event_sink: Option<EventSink>,
    pid: u32,
    inner: Arc<ProcInner>,
    clock: Arc<dyn Clock>,
    grace_ms: u64,
}

impl ManagedTask {
    /// Restore a durable (non-live) task from the store.
    pub fn restored(record: TaskRecord, store: Arc<TaskStore>, clock: Arc<dyn Clock>) -> Arc<Self> {
        Arc::new(Self {
            record: Mutex::new(record),
            store,
            event_sink: None,
            pid: 0,
            inner: Arc::new(ProcInner {
                stdout: Mutex::new(String::new()),
                stderr: Mutex::new(String::new()),
                done: Mutex::new(true),
                cv: Condvar::new(),
                timed_out: AtomicBool::new(false),
                stop_requested: AtomicBool::new(false),
                stop_reason: Mutex::new(None),
                timeout_generation: AtomicU64::new(0),
            }),
            clock,
            grace_ms: TERM_GRACE_MS,
        })
    }

    #[allow(clippy::result_large_err)]
    pub fn spawn(
        record: TaskRecord,
        store: Arc<TaskStore>,
        event_sink: Option<EventSink>,
        spec: TaskSpec,
        clock: Arc<dyn Clock>,
        grace_ms: u64,
    ) -> Result<Arc<Self>, (TaskRecord, String)> {
        let output_path = record.output_path.clone();
        let mut command = Command::new(&spec.program);
        command
            .args(&spec.args)
            .current_dir(&spec.cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(env) = &spec.env {
            command.env_clear();
            for (key, value) in env {
                command.env(key, value);
            }
        }
        let keep_alive = spec.keep_alive.clone();
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        #[cfg(target_os = "linux")]
        if let Some(launch) = spec.sandbox_launch.clone() {
            use std::os::unix::process::CommandExt;
            // SAFETY: apply_raw only calls raw syscalls/libc on preallocated data.
            unsafe {
                command.pre_exec(move || {
                    launch
                        .apply_raw()
                        .map_err(std::io::Error::from_raw_os_error)
                });
            }
        }
        let mut child: Child = match command.spawn() {
            Ok(child) => child,
            Err(err) => {
                let mut failed = record;
                failed.status = TaskStatus::Failed;
                failed.ended_at = Some(clock.now_ms());
                failed.error = Some(format!("failed to spawn process: {err}"));
                let _ = store.save(&failed);
                return Err((failed, format!("failed to spawn process: {err}")));
            }
        };
        let pid = child.id();
        let log_file = output_path
            .as_deref()
            .and_then(|path| File::create(path).ok())
            .map(|file| Arc::new(Mutex::new(file)));
        let inner = Arc::new(ProcInner {
            stdout: Mutex::new(String::new()),
            stderr: Mutex::new(String::new()),
            done: Mutex::new(false),
            cv: Condvar::new(),
            timed_out: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
            stop_reason: Mutex::new(None),
            timeout_generation: AtomicU64::new(0),
        });
        let task = Arc::new(Self {
            record: Mutex::new(record),
            store: store.clone(),
            event_sink,
            pid,
            inner: inner.clone(),
            clock: clock.clone(),
            grace_ms,
        });
        if let Ok(mut rec) = task.record.lock() {
            rec.started_at = clock.now_ms();
            let _ = store.save(&rec);
            task.emit_created(&rec);
        }
        let active = Arc::new(std::sync::atomic::AtomicUsize::new(2));
        if let Some(pipe) = child.stdout.take() {
            spawn_reader(
                pipe,
                UpdateKind::Stdout,
                task.inner.clone(),
                log_file.clone(),
                spec.on_update.clone(),
                active.clone(),
            );
        } else {
            active.fetch_sub(1, Ordering::SeqCst);
        }
        if let Some(pipe) = child.stderr.take() {
            spawn_reader(
                pipe,
                UpdateKind::Stderr,
                task.inner.clone(),
                log_file,
                spec.on_update.clone(),
                active.clone(),
            );
        } else {
            active.fetch_sub(1, Ordering::SeqCst);
        }
        let wait_task = task.clone();
        let done_tx = spec.done_tx;
        std::thread::spawn(move || {
            let _keep_alive = keep_alive;
            let status = child.wait();
            let deadline = Instant::now() + Duration::from_millis(100);
            while active.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            let code = status.ok().and_then(|s| s.code());
            let final_status = if wait_task.inner.timed_out.load(Ordering::SeqCst) {
                TaskStatus::TimedOut
            } else if wait_task.inner.stop_requested.load(Ordering::SeqCst) {
                TaskStatus::Stopped
            } else if code == Some(0) {
                TaskStatus::Completed
            } else {
                TaskStatus::Failed
            };
            let error = if final_status == TaskStatus::Failed && code.is_none() {
                Some("process terminated by signal".to_string())
            } else {
                None
            };
            if let Ok(mut rec) = wait_task.record.lock() {
                rec.status = final_status;
                rec.exit_code = code;
                rec.ended_at = Some(wait_task.clock.now_ms());
                rec.error = error;
                let _ = wait_task.store.save(&rec);
                wait_task.emit_completed(&rec);
            }
            {
                let mut done = wait_task
                    .inner
                    .done
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                *done = true;
                wait_task.inner.cv.notify_all();
            }
            if let Some(tx) = done_tx {
                let _ = tx.send(wait_task.snapshot());
            }
        });
        if let Some(ms) = spec.timeout_ms {
            task.arm_timeout(Some(ms));
        }
        Ok(task)
    }

    fn arm_timeout(self: &Arc<Self>, timeout_ms: Option<u64>) {
        let generation = self.inner.timeout_generation.fetch_add(1, Ordering::SeqCst) + 1;
        let Some(ms) = timeout_ms else {
            return;
        };
        let deadline = self.clock.now_ms().saturating_add(ms as i64);
        let strong = self.clone();
        std::thread::spawn(move || {
            loop {
                if strong.inner.timeout_generation.load(Ordering::SeqCst) != generation {
                    return;
                }
                if strong.is_done() {
                    return;
                }
                if deadline_expired(Some(deadline), strong.clock.now_ms()) {
                    strong.inner.timed_out.store(true, Ordering::SeqCst);
                    strong.terminate_group();
                    return;
                }
                std::thread::sleep(Duration::from_millis(TIMEOUT_POLL_MS));
            }
        });
    }

    fn terminate_group(&self) {
        if self.is_done() {
            return;
        }
        kill_group(self.pid, libc::SIGTERM);
        if self.wait_done(Duration::from_millis(self.grace_ms)) {
            return;
        }
        kill_group(self.pid, libc::SIGKILL);
        let _ = self.wait_done(Duration::from_secs(2));
    }

    fn is_done(&self) -> bool {
        *self.inner.done.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait_done(&self, timeout: Duration) -> bool {
        let mut done = self.inner.done.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + timeout;
        while !*done {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let (guard, _) = self
                .inner
                .cv
                .wait_timeout(done, remaining)
                .unwrap_or_else(|e| e.into_inner());
            done = guard;
        }
        *done
    }

    pub fn set_timeout(self: &Arc<Self>, timeout_ms: Option<u64>) {
        self.arm_timeout(timeout_ms);
        if let Ok(rec) = self.record.lock()
            && !rec.status.is_terminal()
        {
            self.emit_updated(&rec, "timeout");
        }
    }

    pub fn mark_detached(&self) {
        if let Ok(mut rec) = self.record.lock() {
            if rec.detached {
                return;
            }
            rec.detached = true;
            let _ = self.store.save(&rec);
            self.emit_updated(&rec, "detached");
        }
    }

    pub fn mark_reported(&self) {
        if let Ok(mut rec) = self.record.lock()
            && !rec.reported
        {
            rec.reported = true;
            let _ = self.store.save(&rec);
        }
    }

    pub fn take_unreported_terminal(&self) -> bool {
        let Ok(mut rec) = self.record.lock() else {
            return false;
        };
        if rec.status.is_terminal() && !rec.reported {
            rec.reported = true;
            let _ = self.store.save(&rec);
            true
        } else {
            false
        }
    }

    pub fn stop(&self, reason: Option<&str>) -> bool {
        if self.is_done() {
            return true;
        }
        self.inner.stop_requested.store(true, Ordering::SeqCst);
        if let Ok(mut slot) = self.inner.stop_reason.lock() {
            *slot = Some(reason.unwrap_or("Stopped by TaskStop").to_string());
        }
        self.inner.timeout_generation.fetch_add(1, Ordering::SeqCst);
        self.terminate_group();
        true
    }

    pub fn wait(&self, timeout_ms: u64) -> TaskSnapshot {
        let _ = self.wait_done(Duration::from_millis(timeout_ms));
        self.snapshot()
    }

    pub fn snapshot(&self) -> TaskSnapshot {
        let rec = self
            .record
            .lock()
            .map(|r| r.clone())
            .unwrap_or_else(|e| e.into_inner().clone());
        let stdout = self
            .inner
            .stdout
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        let stderr = self
            .inner
            .stderr
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default();
        TaskSnapshot {
            task_id: rec.id,
            description: rec.description,
            pid: self.pid,
            status: rec.status,
            exit_code: rec.exit_code,
            stdout,
            stderr,
            kind: rec.kind,
            started_at: rec.started_at,
            ended_at: rec.ended_at,
            output_path: rec.output_path,
            command: rec.command,
            owner_turn: rec.owner_turn,
            detached: rec.detached,
        }
    }

    pub fn record(&self) -> TaskRecord {
        self.record
            .lock()
            .map(|r| r.clone())
            .unwrap_or_else(|e| e.into_inner().clone())
    }

    pub fn stop_reason(&self) -> Option<String> {
        self.inner.stop_reason.lock().ok().and_then(|r| r.clone())
    }

    pub fn is_terminal(&self) -> bool {
        self.record
            .lock()
            .map(|r| r.status.is_terminal())
            .unwrap_or(true)
    }
}
