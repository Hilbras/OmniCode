//! Inline TaskPort manager: threads + process groups (spec 0021c).

use std::collections::HashMap;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use crate::contract::{ToolUpdate, UpdateKind};
use crate::limits::{BASH_KILL_GRACE_MS, BASH_OUTPUT_CAPTURE_BYTES};
use crate::task_port::{TaskKind, TaskPort, TaskSnapshot, TaskSpec, TaskStatus, UpdateCallback};

struct InnerTask {
    id: String,
    description: String,
    pid: u32,
    status: Mutex<TaskStatus>,
    exit_code: Mutex<Option<i32>>,
    stdout: Mutex<String>,
    stderr: Mutex<String>,
    done: Mutex<bool>,
    cv: Condvar,
    timed_out: AtomicBool,
    stop_requested: AtomicBool,
}

impl InnerTask {
    fn is_done(&self) -> bool {
        *self.done.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn snapshot(&self) -> TaskSnapshot {
        let status = *self.status.lock().unwrap_or_else(|e| e.into_inner());
        let exit_code = *self.exit_code.lock().unwrap_or_else(|e| e.into_inner());
        let stdout = self
            .stdout
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let stderr = self
            .stderr
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        TaskSnapshot {
            task_id: self.id.clone(),
            description: self.description.clone(),
            pid: self.pid,
            status,
            exit_code,
            stdout,
            stderr,
            kind: TaskKind::Process,
            started_at: 0,
            ended_at: None,
            output_path: None,
            command: None,
            owner_turn: None,
            detached: false,
        }
    }

    fn append(&self, kind: UpdateKind, text: &str) {
        let mutex = match kind {
            UpdateKind::Stdout => &self.stdout,
            _ => &self.stderr,
        };
        let mut guard = mutex.lock().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= BASH_OUTPUT_CAPTURE_BYTES {
            return;
        }
        let remaining = BASH_OUTPUT_CAPTURE_BYTES - guard.len();
        let mut end = text.len().min(remaining);
        while end > 0 && !text.is_char_boundary(end) {
            end -= 1;
        }
        guard.push_str(&text[..end]);
    }

    fn wait_done(&self, timeout: Duration) -> bool {
        let mut done = self.done.lock().unwrap_or_else(|e| e.into_inner());
        let deadline = Instant::now() + timeout;
        while !*done {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let (guard, _) = self
                .cv
                .wait_timeout(done, remaining)
                .unwrap_or_else(|e| e.into_inner());
            done = guard;
        }
        *done
    }
}

/// Inline `TaskPort` backed by threads + process groups.
pub struct InlineTaskManager {
    tasks: Mutex<HashMap<String, Arc<InnerTask>>>,
    counter: AtomicU64,
    grace_ms: u64,
}

impl Default for InlineTaskManager {
    fn default() -> Self {
        Self::new()
    }
}

impl InlineTaskManager {
    pub fn new() -> Self {
        Self::with_grace_ms(BASH_KILL_GRACE_MS)
    }

    pub fn with_grace_ms(grace_ms: u64) -> Self {
        Self {
            tasks: Mutex::new(HashMap::new()),
            counter: AtomicU64::new(0),
            grace_ms,
        }
    }

    /// Process-wide fallback manager when no TaskPort is injected.
    pub fn global() -> Arc<Self> {
        static GLOBAL: std::sync::OnceLock<Arc<InlineTaskManager>> = std::sync::OnceLock::new();
        GLOBAL
            .get_or_init(|| Arc::new(InlineTaskManager::new()))
            .clone()
    }

    fn terminate(&self, task: &Arc<InnerTask>, timed_out: bool) {
        if task.is_done() {
            return;
        }
        if timed_out {
            task.timed_out.store(true, Ordering::SeqCst);
        } else {
            task.stop_requested.store(true, Ordering::SeqCst);
        }
        kill_group(task.pid, libc::SIGTERM);
        if task.wait_done(Duration::from_millis(self.grace_ms)) {
            return;
        }
        kill_group(task.pid, libc::SIGKILL);
        let _ = task.wait_done(Duration::from_secs(2));
    }

    fn arm_timeout(&self, task: Arc<InnerTask>, timeout_ms: u64) {
        let grace_ms = self.grace_ms;
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(timeout_ms));
            if task.is_done() {
                return;
            }
            task.timed_out.store(true, Ordering::SeqCst);
            kill_group(task.pid, libc::SIGTERM);
            if !task.wait_done(Duration::from_millis(grace_ms)) {
                kill_group(task.pid, libc::SIGKILL);
                let _ = task.wait_done(Duration::from_secs(2));
            }
        });
    }
}

impl TaskPort for InlineTaskManager {
    fn start(&self, spec: TaskSpec) -> Result<String, String> {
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
        let mut child = command
            .spawn()
            .map_err(|e| format!("failed to spawn bash: {e}"))?;
        let pid = child.id();
        let id = format!("task-{}", self.counter.fetch_add(1, Ordering::SeqCst) + 1);
        let task = Arc::new(InnerTask {
            id: id.clone(),
            description: spec.description.clone(),
            pid,
            status: Mutex::new(TaskStatus::Running),
            exit_code: Mutex::new(None),
            stdout: Mutex::new(String::new()),
            stderr: Mutex::new(String::new()),
            done: Mutex::new(false),
            cv: Condvar::new(),
            timed_out: AtomicBool::new(false),
            stop_requested: AtomicBool::new(false),
        });
        self.tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.clone(), task.clone());
        let active = Arc::new(AtomicUsize::new(2));
        if let Some(pipe) = child.stdout.take() {
            spawn_reader(
                pipe,
                UpdateKind::Stdout,
                task.clone(),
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
                task.clone(),
                spec.on_update.clone(),
                active.clone(),
            );
        } else {
            active.fetch_sub(1, Ordering::SeqCst);
        }
        if let Some(ms) = spec.timeout_ms {
            self.arm_timeout(task.clone(), ms);
        }
        std::thread::spawn(move || {
            let _keep_alive = keep_alive;
            let status = child.wait();
            let deadline = Instant::now() + Duration::from_millis(100);
            while active.load(Ordering::SeqCst) > 0 && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(1));
            }
            let code = status.ok().and_then(|s| s.code());
            let final_status = if task.timed_out.load(Ordering::SeqCst) {
                TaskStatus::TimedOut
            } else if task.stop_requested.load(Ordering::SeqCst) {
                TaskStatus::Killed
            } else if code == Some(0) {
                TaskStatus::Completed
            } else {
                TaskStatus::Failed
            };
            *task.exit_code.lock().unwrap_or_else(|e| e.into_inner()) = code;
            *task.status.lock().unwrap_or_else(|e| e.into_inner()) = final_status;
            {
                let mut done = task.done.lock().unwrap_or_else(|e| e.into_inner());
                *done = true;
                task.cv.notify_all();
            }
            if let Some(tx) = spec.done_tx {
                let _ = tx.send(task.snapshot());
            }
        });
        Ok(id)
    }

    fn snapshot(&self, task_id: &str) -> Option<TaskSnapshot> {
        let task = self
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(task_id)
            .cloned()?;
        Some(task.snapshot())
    }

    fn wait(&self, task_id: &str, timeout_ms: u64) -> Option<TaskSnapshot> {
        let task = self
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(task_id)
            .cloned()?;
        let _ = task.wait_done(Duration::from_millis(timeout_ms));
        Some(task.snapshot())
    }

    fn stop(&self, task_id: &str) -> bool {
        let task = self
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(task_id)
            .cloned();
        match task {
            Some(task) => {
                self.terminate(&task, false);
                true
            }
            None => false,
        }
    }

    fn list(&self) -> Vec<TaskSnapshot> {
        let tasks: Vec<Arc<InnerTask>> = self
            .tasks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        let mut out: Vec<TaskSnapshot> = tasks.iter().map(|t| t.snapshot()).collect();
        out.sort_by(|a, b| a.task_id.cmp(&b.task_id));
        out
    }

    fn set_timeout(&self, task_id: &str, timeout_ms: Option<u64>) {
        if let Some(ms) = timeout_ms {
            let task = self
                .tasks
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .get(task_id)
                .cloned();
            if let Some(task) = task
                && !task.is_done()
            {
                self.arm_timeout(task, ms);
            }
        }
    }
}

fn spawn_reader<R: Read + Send + 'static>(
    mut pipe: R,
    kind: UpdateKind,
    task: Arc<InnerTask>,
    on_update: Option<UpdateCallback>,
    active: Arc<AtomicUsize>,
) {
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let text = String::from_utf8_lossy(&buf[..n]).to_string();
                    task.append(kind, &text);
                    if let Some(cb) = &on_update {
                        cb(ToolUpdate {
                            kind,
                            text,
                            percent: None,
                        });
                    }
                }
            }
        }
        active.fetch_sub(1, Ordering::SeqCst);
    });
}

/// Send a signal to the whole process group led by `pid` (Unix).
#[cfg(unix)]
fn kill_group(pid: u32, signal: i32) {
    if pid == 0 || pid > i32::MAX as u32 {
        return;
    }
    // SAFETY: kill(2) with a negative pid signals the process group only; the
    // group was created with setpgid(pid, pid) via CommandExt::process_group.
    unsafe {
        libc::kill(-(pid as i32), signal);
    }
}

#[cfg(not(unix))]
fn kill_group(_pid: u32, _signal: i32) {}
