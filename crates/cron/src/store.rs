//! Per-session durable cron jobs (`sessions/<id>/cron.json`, atomic write,
//! tolerant load, 8-hex deterministic ids, sorted list).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::schedule::{ParsedSchedule, parse_schedule};
use crate::{CronError, CronResult};

pub const CRON_FILE: &str = "cron.json";
pub const CRON_VERSION: u32 = 1;

/// One durable cron job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronJob {
    pub id: String,
    /// Raw schedule string (5-field cron, duration, every-phrase or ISO).
    pub schedule: String,
    /// IANA timezone pin (None = system local timezone).
    #[serde(default)]
    pub timezone: Option<String>,
    pub prompt: String,
    pub created_at: i64,
    pub recurring: bool,
    /// Jittered next fire timestamp (Unix ms).
    pub next_run_at: i64,
    /// Slot stamped BEFORE dispatch (at-most-once crash safety).
    #[serde(default)]
    pub pending_slot: Option<i64>,
    /// Per-job catch-up grace in minutes (`0` = never).
    #[serde(default)]
    pub grace_minutes: Option<u32>,
    /// Per-job catch-up toggle (None = service default).
    #[serde(default)]
    pub catch_up_missed: Option<bool>,
    #[serde(default)]
    pub last_fired_at: Option<i64>,
}

/// Input for creating a job (service fills id/created_at/next_run_at).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewJob {
    pub schedule: String,
    pub timezone: Option<String>,
    pub prompt: String,
    pub recurring: bool,
    pub grace_minutes: Option<u32>,
    pub catch_up_missed: Option<bool>,
}

impl NewJob {
    pub fn new(schedule: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self {
            schedule: schedule.into(),
            timezone: None,
            prompt: prompt.into(),
            recurring: true,
            grace_minutes: None,
            catch_up_missed: None,
        }
    }

    pub fn timezone(mut self, timezone: Option<String>) -> Self {
        self.timezone = timezone;
        self
    }

    pub fn recurring(mut self, recurring: bool) -> Self {
        self.recurring = recurring;
        self
    }

    pub fn grace_minutes(mut self, minutes: Option<u32>) -> Self {
        self.grace_minutes = minutes;
        self
    }

    pub fn catch_up_missed(mut self, catch_up: Option<bool>) -> Self {
        self.catch_up_missed = catch_up;
        self
    }
}

impl CronJob {
    /// Parse this job's schedule (timezone pin lives on the job/schedule).
    pub fn parsed_schedule(&self) -> CronResult<ParsedSchedule> {
        parse_schedule(&self.schedule, self.timezone.as_deref())
    }

    pub fn human_schedule(&self) -> String {
        self.parsed_schedule()
            .map(|s| s.human_schedule(self.recurring))
            .unwrap_or_else(|_| self.schedule.clone())
    }

    pub fn next_fire_at(&self) -> i64 {
        self.next_run_at
    }

    pub fn is_stale(&self, now_ms: i64) -> bool {
        self.recurring && crate::jitter::is_stale(self.created_at, now_ms, false)
    }
}

/// Versioned cron.json document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CronFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub next_seq: u64,
    #[serde(default)]
    pub jobs: Vec<CronJob>,
}

fn default_version() -> u32 {
    CRON_VERSION
}

impl Default for CronFile {
    fn default() -> Self {
        Self {
            version: CRON_VERSION,
            next_seq: 0,
            jobs: Vec::new(),
        }
    }
}

impl CronFile {
    /// Jobs ordered by next fire time (then id).
    pub fn sorted_jobs(&self) -> Vec<CronJob> {
        let mut jobs = self.jobs.clone();
        jobs.sort_by(|a, b| {
            a.next_run_at
                .cmp(&b.next_run_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        jobs
    }
}

/// Deterministic 8-hex job id from the created sequence + collision counter.
pub fn derive_job_id(session_id: &str, next_seq: u64, counter: u64) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"omnicode-cron:");
    hasher.update(session_id.as_bytes());
    hasher.update(b":");
    hasher.update(next_seq.to_string().as_bytes());
    hasher.update(b":");
    hasher.update(counter.to_string().as_bytes());
    let hex = hasher.finalize().to_hex().to_string();
    hex[..8].to_string()
}

/// Durable per-session cron store rooted at `<home>/sessions/<id>/cron.json`.
#[derive(Debug, Clone)]
pub struct CronStore {
    path: PathBuf,
    session_id: String,
}

impl CronStore {
    pub fn new(home: &Path, session_id: &str) -> Self {
        Self {
            path: home.join("sessions").join(session_id).join(CRON_FILE),
            session_id: session_id.to_string(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    /// Load jobs; missing file is an empty document, invalid JSON is a typed
    /// error. Unknown fields are ignored (forward compatibility).
    pub fn load(&self) -> CronResult<CronFile> {
        let raw = match std::fs::read_to_string(&self.path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(CronFile::default());
            }
            Err(err) => return Err(CronError::Io(err)),
        };
        let mut file: CronFile = serde_json::from_str(&raw)?;
        if file.version == 0 {
            file.version = CRON_VERSION;
        }
        Ok(file)
    }

    /// Atomic write (`cron.json.tmp` + rename); creates the session directory.
    pub fn save(&self, file: &CronFile) -> CronResult<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(file)?;
        std::fs::write(&tmp, bytes)?;
        if let Err(err) = std::fs::rename(&tmp, &self.path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(CronError::Io(err));
        }
        Ok(())
    }

    /// Insert/replace a job and atomically persist the document.
    pub fn upsert(&self, file: &mut CronFile, job: CronJob) -> CronResult<()> {
        if let Some(existing) = file.jobs.iter_mut().find(|j| j.id == job.id) {
            *existing = job;
        } else {
            file.jobs.push(job);
        }
        self.save(file)
    }

    /// Remove a job by id; returns the removed job (None when absent).
    pub fn remove(&self, file: &mut CronFile, id: &str) -> CronResult<Option<CronJob>> {
        let removed = file
            .jobs
            .iter()
            .position(|j| j.id == id)
            .map(|idx| file.jobs.remove(idx));
        if removed.is_some() {
            self.save(file)?;
        }
        Ok(removed)
    }
}

/// Per-home tick lock (`<home>/cron/.tick.lock`). One ticker per home; the
/// lock file is created exclusively and removed on drop.
#[derive(Debug)]
pub struct TickLock {
    path: PathBuf,
}

impl TickLock {
    pub fn acquire(home: &Path, owner: &str, now_ms: i64) -> CronResult<Self> {
        let path = home.join(crate::limits::TICK_LOCK_REL);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        match create_lock(&path, owner, now_ms) {
            Ok(()) => Ok(Self { path }),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                let raw = std::fs::read_to_string(&path).unwrap_or_default();
                let holder = raw
                    .lines()
                    .next()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("another ticker")
                    .to_string();
                // A crashed ticker leaves its lock behind. Reclaim only when the
                // recorded PID is provably gone; live/unreadable locks stay held.
                let dead_pid = raw
                    .lines()
                    .nth(1)
                    .and_then(|line| line.trim().parse::<u32>().ok())
                    .is_some_and(|pid| pid != std::process::id() && !pid_alive(pid));
                if dead_pid {
                    let _ = std::fs::remove_file(&path);
                    return match create_lock(&path, owner, now_ms) {
                        Ok(()) => Ok(Self { path }),
                        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                            Err(CronError::Locked(holder))
                        }
                        Err(err) => Err(CronError::Io(err)),
                    };
                }
                Err(CronError::Locked(holder))
            }
            Err(err) => Err(CronError::Io(err)),
        }
    }
}

fn create_lock(path: &Path, owner: &str, now_ms: i64) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?;
    let _ = writeln!(file, "{owner}");
    let _ = writeln!(file, "{}", std::process::id());
    let _ = writeln!(file, "{now_ms}");
    Ok(())
}

fn pid_alive(pid: u32) -> bool {
    #[cfg(target_os = "linux")]
    {
        Path::new("/proc").join(pid.to_string()).exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = pid;
        true
    }
}

impl Drop for TickLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}
