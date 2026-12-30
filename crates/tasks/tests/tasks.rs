//! Task manager tests (spec 0020a): short real processes, exit codes, SIGKILL
//! escalation, injected-clock timeouts, durable store/restore, caps, shutdown.

use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use omnicode_tasks::{
    Clock, TaskError, TaskManager, TaskManagerConfig, record::TaskRecord, record::TaskStore,
};
use omnicode_tools::task_port::{TaskKind, TaskPort, TaskSpec, TaskStatus};
use serde_json::Value;
struct FakeClock {
    now: AtomicI64,
}

impl FakeClock {
    fn new(now: i64) -> Arc<Self> {
        Arc::new(Self {
            now: AtomicI64::new(now),
        })
    }
    fn advance(&self, ms: i64) {
        self.now.fetch_add(ms, Ordering::SeqCst);
    }
}

impl Clock for FakeClock {
    fn now_ms(&self) -> i64 {
        self.now.load(Ordering::SeqCst)
    }
}

fn sh_spec(command: &str) -> TaskSpec {
    TaskSpec {
        program: "/bin/bash".into(),
        args: vec!["-c".into(), command.into()],
        cwd: std::env::temp_dir(),
        description: "test task".into(),
        timeout_ms: None,
        on_update: None,
        done_tx: None,
        kind: TaskKind::Process,
        owner_turn: Some(1),
        output_path: None,
        detached: true,
        sandbox_launch: None,
        env: None,
        keep_alive: None,
    }
}

fn manager(dir: &std::path::Path, clock: Arc<dyn Clock>) -> Arc<TaskManager> {
    let events: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    let cfg = TaskManagerConfig::new(dir.join("tasks"))
        .with_session("s-1")
        .with_agent("main")
        .with_clock(clock)
        .with_grace_ms(100)
        .with_event_sink(Arc::new(move |kind, payload| {
            sink.lock().unwrap().push((kind.to_string(), payload));
        }));
    TaskManager::open(cfg).unwrap()
}

fn wait_status(manager: &TaskManager, id: &str, want: TaskStatus) -> bool {
    for _ in 0..300 {
        if manager.snapshot(id).is_some_and(|snap| snap.status == want) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

fn pid_alive(pid: u32) -> bool {
    std::process::Command::new("kill")
        .arg("-0")
        .arg(pid.to_string())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn wait_gone(pid: u32) -> bool {
    for _ in 0..80 {
        if !pid_alive(pid) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}

#[test]
fn short_real_process_exit_codes_log_and_events() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager(dir.path(), omnicode_tasks::system_clock());
    let id = m.start(sh_spec("printf hi")).unwrap();
    assert_eq!(id, "task-1");
    let done = m.wait(&id, 3_000).unwrap();
    assert_eq!(done.status, TaskStatus::Completed);
    assert_eq!(done.exit_code, Some(0));
    assert_eq!(done.stdout, "hi");
    assert_eq!(done.kind, TaskKind::Process);
    assert_eq!(done.owner_turn, Some(1));
    let path = done.output_path.clone().expect("output path");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "hi");
    let rec = m.record(&id).unwrap();
    assert_eq!(rec.session, "s-1");
    assert_eq!(rec.agent, "main");
    assert_eq!(rec.command.as_deref(), Some("printf hi"));
    assert!(rec.detached);
    assert!(rec.ended_at.is_some());
    let stored: TaskRecord = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join("tasks/task-1.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(stored.status, TaskStatus::Completed);
    assert_eq!(stored.exit_code, Some(0));

    let failed_id = m.start(sh_spec("printf bad >&2; exit 3")).unwrap();
    let failed = m.wait(&failed_id, 3_000).unwrap();
    assert_eq!(failed.status, TaskStatus::Failed);
    assert_eq!(failed.exit_code, Some(3));
    assert_eq!(failed.stderr, "bad");
}

#[test]
fn stop_escalates_sigterm_to_sigkill_and_leaves_no_orphan() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager(dir.path(), omnicode_tasks::system_clock());
    let pidfile = dir.path().join("child.pid");
    let command = format!(
        "trap '' TERM; sleep 30 & echo $! > {}; wait",
        pidfile.display()
    );
    let id = m.start(sh_spec(&command)).unwrap();
    for _ in 0..100 {
        if pidfile.exists() && !std::fs::read_to_string(&pidfile).unwrap().trim().is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let child_pid: u32 = std::fs::read_to_string(&pidfile)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    assert!(pid_alive(child_pid));
    let started = Instant::now();
    assert!(m.stop_with_reason(&id, Some("test stop")));
    let elapsed = started.elapsed();
    assert!(
        elapsed >= Duration::from_millis(100),
        "must wait grace before SIGKILL: {elapsed:?}"
    );
    assert!(elapsed < Duration::from_secs(5), "{elapsed:?}");
    assert!(wait_gone(child_pid), "grandchild {child_pid} survived");
    let done = m.wait(&id, 2_000).unwrap();
    assert_eq!(done.status, TaskStatus::Stopped);
    assert!(!pid_alive(done.pid));
}

#[test]
fn background_timeout_uses_injected_clock() {
    let dir = tempfile::tempdir().unwrap();
    let clock = FakeClock::new(10_000);
    let m = manager(dir.path(), clock.clone());
    let mut spec = sh_spec("sleep 30");
    spec.timeout_ms = Some(5_000);
    let id = m.start(spec).unwrap();
    let pid = m.snapshot(&id).unwrap().pid;
    clock.advance(4_000);
    std::thread::sleep(Duration::from_millis(60));
    assert_eq!(m.snapshot(&id).unwrap().status, TaskStatus::Running);
    clock.advance(1_100);
    assert!(wait_status(&m, &id, TaskStatus::TimedOut));
    assert!(wait_gone(pid), "timed-out process {pid} survived");
    let rec = m.record(&id).unwrap();
    assert_eq!(rec.ended_at, Some(15_100));
}

#[test]
fn output_preview_keeps_newest_32kb() {
    let dir = tempfile::tempdir().unwrap();
    let m = manager(dir.path(), omnicode_tasks::system_clock());
    let id = m
        .start(sh_spec(
            "head -c 40000 /dev/zero | tr '\\0' 'a'; printf TAILMARK",
        ))
        .unwrap();
    let done = m.wait(&id, 3_000).unwrap();
    assert_eq!(done.status, TaskStatus::Completed);
    assert!(done.stdout.len() <= 32 * 1024);
    assert!(done.stdout.ends_with("TAILMARK"));
    assert!(!done.stdout.starts_with('a') || done.stdout.len() < 33_000);
    let path = done.output_path.unwrap();
    assert!(std::fs::metadata(path).unwrap().len() > 40_000);
}

#[test]
fn max_running_cap_and_shutdown_keep_alive() {
    let dir = tempfile::tempdir().unwrap();
    let m = TaskManager::open(
        TaskManagerConfig::new(dir.path().join("tasks"))
            .with_max_running(Some(1))
            .with_grace_ms(100),
    )
    .unwrap();
    let id = m.start(sh_spec("sleep 30")).unwrap();
    let err = m.start(sh_spec("printf second")).unwrap_err();
    assert!(err.contains("max_running_tasks limit reached (1)"), "{err}");
    assert!(m.stop_with_reason(&id, Some("done")));
    let id2 = m.start(sh_spec("printf second")).unwrap();
    let done = m.wait(&id2, 2_000).unwrap();
    assert_eq!(done.status, TaskStatus::Completed);

    // keep_alive_on_exit=true leaves running tasks untouched on shutdown.
    let keep = TaskManager::open(
        TaskManagerConfig::new(dir.path().join("tasks-keep"))
            .with_keep_alive(true)
            .with_grace_ms(100),
    )
    .unwrap();
    let keep_id = keep.start(sh_spec("sleep 30")).unwrap();
    keep.shutdown();
    assert_eq!(keep.snapshot(&keep_id).unwrap().status, TaskStatus::Running);
    keep.stop_with_reason(&keep_id, Some("cleanup"));

    // Default keep_alive=false stops running tasks on shutdown.
    let stop =
        TaskManager::open(TaskManagerConfig::new(dir.path().join("tasks-stop")).with_grace_ms(100))
            .unwrap();
    let stop_id = stop.start(sh_spec("sleep 30")).unwrap();
    let pid = stop.snapshot(&stop_id).unwrap().pid;
    stop.shutdown();
    let done = stop.wait(&stop_id, 2_000).unwrap();
    assert_eq!(done.status, TaskStatus::Stopped);
    assert!(wait_gone(pid));
}

#[test]
fn store_restore_marks_orphaned_running_tasks_interrupted() {
    let dir = tempfile::tempdir().unwrap();
    let store = TaskStore::new(dir.path().join("tasks")).unwrap();
    let running = TaskRecord {
        id: "task-1".into(),
        session: "s-1".into(),
        agent: "main".into(),
        kind: TaskKind::Process,
        status: TaskStatus::Running,
        description: "orphan".into(),
        started_at: 50,
        ended_at: None,
        exit_code: None,
        output_path: Some(store.log_path("task-1").display().to_string()),
        command: Some("sleep 100".into()),
        detached: true,
        owner_turn: Some(2),
        error: None,
        reported: false,
    };
    let done = TaskRecord {
        id: "task-2".into(),
        status: TaskStatus::Completed,
        exit_code: Some(0),
        ended_at: Some(80),
        ..running.clone()
    };
    store.save(&running).unwrap();
    store.save(&done).unwrap();
    let m = TaskManager::open(
        TaskManagerConfig::new(dir.path().join("tasks")).with_clock(Arc::new(ConstantClock(1_000))),
    )
    .unwrap();
    let t1 = m.record("task-1").unwrap();
    assert_eq!(t1.status, TaskStatus::Failed);
    assert_eq!(t1.ended_at, Some(1_000));
    assert!(t1.error.as_deref().unwrap().contains("interrupted"));
    let t2 = m.record("task-2").unwrap();
    assert_eq!(t2.status, TaskStatus::Completed);
    // Restored records appear in TaskList all-data.
    assert_eq!(m.list().len(), 2);
    assert_eq!(m.records(false, 20).len(), 2);
    assert_eq!(m.records(true, 20).len(), 0);
    // New ids continue after the restored max.
    let next = m.start(sh_spec("printf next")).unwrap();
    assert_eq!(next, "task-3");
}

struct ConstantClock(i64);
impl Clock for ConstantClock {
    fn now_ms(&self) -> i64 {
        self.0
    }
}

#[test]
fn invalid_store_dir_and_missing_snapshot_errors() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("not-dir");
    std::fs::write(&file, "x").unwrap();
    let err = TaskManager::open(TaskManagerConfig::new(file))
        .err()
        .unwrap();
    assert!(matches!(err, TaskError::Io(_)), "{err}");
    let m = manager(dir.path(), omnicode_tasks::system_clock());
    assert!(m.snapshot("missing").is_none());
    assert!(m.record("missing").is_none());
    assert!(!m.stop("missing"));
    assert!(m.wait("missing", 10).is_none());
}

#[test]
fn lifecycle_events_created_updated_completed() {
    let dir = tempfile::tempdir().unwrap();
    let events: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    let m = TaskManager::open(
        TaskManagerConfig::new(dir.path().join("tasks"))
            .with_grace_ms(80)
            .with_event_sink(Arc::new(move |kind, payload| {
                sink.lock().unwrap().push((kind.to_string(), payload));
            })),
    )
    .unwrap();
    let mut spec = sh_spec("sleep 30");
    spec.detached = false;
    let id = m.start(spec).unwrap();
    m.mark_detached(&id);
    assert!(m.stop_with_reason(&id, Some("event stop")));
    let _ = m.wait(&id, 2_000);
    let recorded = events.lock().unwrap();
    let kinds: Vec<&str> = recorded.iter().map(|(k, _)| k.as_str()).collect();
    assert!(kinds.contains(&"task_created"), "{kinds:?}");
    assert!(kinds.contains(&"task_updated"), "{kinds:?}");
    assert!(kinds.contains(&"task_completed"), "{kinds:?}");
    let created = recorded.iter().find(|(k, _)| k == "task_created").unwrap();
    assert_eq!(created.1["task_id"], id);
    assert_eq!(created.1["kind"], "process");
    let updated = recorded.iter().find(|(k, _)| k == "task_updated").unwrap();
    assert_eq!(updated.1["change"], "detached");
    let completed = recorded
        .iter()
        .find(|(k, _)| k == "task_completed")
        .unwrap();
    assert_eq!(completed.1["status"], "stopped");
    assert!(completed.1["output_path"].is_string());
}

// Silence unused import in some feature combinations.
#[allow(dead_code)]
fn _unused(_: AtomicBool) {}

#[test]
fn restore_emits_interrupted_update_event() {
    let dir = tempfile::tempdir().unwrap();
    let store = TaskStore::new(dir.path().join("tasks")).unwrap();
    let running = TaskRecord {
        id: "task-1".into(),
        session: "s-1".into(),
        agent: "main".into(),
        kind: TaskKind::Process,
        status: TaskStatus::Running,
        description: "orphan".into(),
        started_at: 50,
        ended_at: None,
        exit_code: None,
        output_path: None,
        command: Some("sleep 100".into()),
        detached: true,
        owner_turn: Some(1),
        error: None,
        reported: false,
    };
    store.save(&running).unwrap();
    let events: Arc<Mutex<Vec<(String, Value)>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = events.clone();
    let _ = TaskManager::open(
        TaskManagerConfig::new(dir.path().join("tasks"))
            .with_clock(Arc::new(ConstantClock(5_000)))
            .with_event_sink(Arc::new(move |kind, payload| {
                sink.lock().unwrap().push((kind.to_string(), payload));
            })),
    )
    .unwrap();
    let recorded = events.lock().unwrap();
    let updated = recorded
        .iter()
        .find(|(kind, payload)| kind == "task_updated" && payload["change"] == "interrupted")
        .expect("interrupted update event");
    assert_eq!(updated.1["task_id"], "task-1");
    assert_eq!(updated.1["status"], "failed");
    assert!(updated.1["error"].as_str().unwrap().contains("interrupted"));
}
