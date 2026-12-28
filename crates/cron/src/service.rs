//! Cron service facade: durable job CRUD, events, fire envelope/origin types
//! and the injectable dispatcher seam (tick loop lives in `service_tick.rs`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use serde_json::{Value, json};

use crate::jitter::jittered_fire;
use crate::limits::{Clock, CronConfig, MAX_JOBS_PER_SESSION, MAX_PROMPT_BYTES};
use crate::occurrences::{Occurrence, OccurrenceLedger};
use crate::schedule::ParsedSchedule;
use crate::store::{CronFile, CronJob, CronStore, NewJob, TickLock, derive_job_id};
use crate::{CronError, CronResult};

pub type FireDispatcher = Arc<dyn Fn(CronFire) -> Result<(), String> + Send + Sync>;
pub type CronEventSink = Arc<dyn Fn(CronEvent) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CronOrigin {
    pub kind: String,
    pub job_id: String,
    pub cron: String,
    pub recurring: bool,
    pub coalesced_count: usize,
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronFire {
    pub job_id: String,
    /// Owner session that created the job (audit/control link).
    pub owner_session_id: String,
    /// Dedicated cron session for this delivery (never mutates the owner
    /// conversation mid-turn).
    pub session_id: String,
    /// Cron session memory is skipped (`skip_memory=True`).
    pub skip_memory: bool,
    pub scheduled_instant: i64,
    pub fired_at: i64,
    pub schedule: String,
    pub prompt: String,
    pub coalesced_count: usize,
    pub stale: bool,
    pub recurring: bool,
    pub origin: CronOrigin,
    pub envelope: String,
}

impl CronFire {
    pub fn build(
        job: &CronJob,
        owner_session_id: &str,
        scheduled_instant: i64,
        fired_at: i64,
        coalesced_count: usize,
        stale: bool,
    ) -> Self {
        let origin = CronOrigin {
            kind: "cron".to_string(),
            job_id: job.id.clone(),
            cron: job.schedule.clone(),
            recurring: job.recurring,
            coalesced_count,
            stale,
        };
        let envelope = render_cron_fire_xml(
            &job.id,
            &job.schedule,
            job.recurring,
            coalesced_count,
            stale,
            &job.prompt,
        );
        Self {
            job_id: job.id.clone(),
            owner_session_id: owner_session_id.to_string(),
            session_id: cron_session_id(&job.id),
            skip_memory: true,
            scheduled_instant,
            fired_at,
            schedule: job.schedule.clone(),
            prompt: job.prompt.clone(),
            coalesced_count,
            stale,
            recurring: job.recurring,
            origin,
            envelope,
        }
    }
}

/// Dedicated session id for cron deliveries (`own session`, memory skipped).
pub fn cron_session_id(job_id: &str) -> String {
    format!("cron-{job_id}")
}

/// Render the old `<cron-fire ...>` prompt envelope.
pub fn render_cron_fire_xml(
    job_id: &str,
    schedule: &str,
    recurring: bool,
    coalesced_count: usize,
    stale: bool,
    prompt: &str,
) -> String {
    let attr = |value: &str| value.replace('&', "&amp;").replace('"', "&quot;");
    format!(
        "<cron-fire jobId=\"{}\" cron=\"{}\" recurring=\"{}\" coalescedCount=\"{}\" stale=\"{}\">\n<prompt>\n{}\n</prompt>\n</cron-fire>",
        attr(job_id),
        attr(schedule),
        recurring,
        coalesced_count,
        stale,
        prompt
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct CronEvent {
    pub kind: &'static str,
    pub payload: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FireRecord {
    pub job_id: String,
    pub scheduled_instant: i64,
    pub coalesced_count: usize,
    pub stale: bool,
    pub recurring: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipRecord {
    pub job_id: String,
    pub scheduled_instant: Option<i64>,
    pub reason: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CronTickReport {
    pub fired: Vec<FireRecord>,
    pub skipped: Vec<SkipRecord>,
    pub deleted: Vec<String>,
    pub watchdog_expired: Vec<Occurrence>,
}

/// Per-session cron service (durable jobs + execution ledger + dispatcher).
pub struct CronService {
    pub(crate) home: PathBuf,
    pub(crate) session_id: String,
    pub(crate) store: CronStore,
    pub(crate) ledger: OccurrenceLedger,
    pub(crate) config: CronConfig,
    pub(crate) clock: Arc<dyn Clock>,
    pub(crate) owner: String,
    pub(crate) dispatcher: FireDispatcher,
    pub(crate) event_sink: Option<CronEventSink>,
}

impl CronService {
    pub fn new(
        home: &Path,
        session_id: &str,
        config: CronConfig,
        clock: Arc<dyn Clock>,
        owner: impl Into<String>,
        dispatcher: FireDispatcher,
    ) -> Self {
        Self {
            home: home.to_path_buf(),
            session_id: session_id.to_string(),
            store: CronStore::new(home, session_id),
            ledger: OccurrenceLedger::new(home, session_id),
            config,
            clock,
            owner: owner.into(),
            dispatcher,
            event_sink: None,
        }
    }

    pub fn with_event_sink(mut self, sink: CronEventSink) -> Self {
        self.event_sink = Some(sink);
        self
    }

    pub fn session_id(&self) -> &str {
        &self.session_id
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn store(&self) -> &CronStore {
        &self.store
    }

    pub fn ledger(&self) -> &OccurrenceLedger {
        &self.ledger
    }

    pub fn clock(&self) -> &Arc<dyn Clock> {
        &self.clock
    }

    pub(crate) fn emit(&self, kind: &'static str, payload: Value) {
        if let Some(sink) = &self.event_sink {
            sink(CronEvent { kind, payload });
        }
    }

    /// Add a validated job; computes its first jittered fire and persists it.
    pub fn add_job(&mut self, new: NewJob) -> CronResult<CronJob> {
        if self.config.disabled {
            return Err(CronError::Disabled);
        }
        if new.prompt.trim().is_empty() {
            return Err(CronError::EmptyPrompt);
        }
        if new.prompt.len() > MAX_PROMPT_BYTES {
            return Err(CronError::PromptTooLarge {
                max: MAX_PROMPT_BYTES,
                got: new.prompt.len(),
            });
        }
        let mut file = self.store.load()?;
        if file.jobs.len() >= MAX_JOBS_PER_SESSION {
            return Err(CronError::CapReached(MAX_JOBS_PER_SESSION));
        }
        let timezone = new
            .timezone
            .clone()
            .or_else(|| self.config.timezone.clone());
        let parsed = crate::schedule::parse_schedule(&new.schedule, timezone.as_deref())?;
        let stored_timezone = parsed.timezone().map(str::to_string).or(timezone);
        let now = self.clock.now_ms();
        let seq = file.next_seq.saturating_add(1);
        let mut counter = 0u64;
        let id = loop {
            let candidate = derive_job_id(&self.session_id, seq, counter);
            if !file.jobs.iter().any(|job| job.id == candidate) {
                break candidate;
            }
            counter = counter.saturating_add(1);
            if counter > 1024 {
                return Err(CronError::InvalidSchedule(
                    "could not derive a unique cron id".into(),
                ));
            }
        };
        file.next_seq = seq;
        let next_run_at =
            jittered_fire(&id, &parsed, now, now, new.recurring, self.config.no_jitter)
                .ok_or_else(|| {
                    CronError::InvalidSchedule("schedule has no future fire time".into())
                })?;
        let job = CronJob {
            id,
            schedule: parsed.raw().to_string(),
            timezone: stored_timezone,
            prompt: new.prompt,
            created_at: now,
            recurring: new.recurring,
            next_run_at,
            pending_slot: None,
            grace_minutes: new.grace_minutes,
            catch_up_missed: new.catch_up_missed,
            last_fired_at: None,
        };
        self.store.upsert(&mut file, job.clone())?;
        self.emit(
            "cron_created",
            json!({
                "job_id": job.id,
                "schedule": job.schedule,
                "recurring": job.recurring,
                "next_fire_at": job.next_run_at,
                "job": job,
            }),
        );
        Ok(job)
    }

    pub fn list_jobs(&self) -> CronResult<Vec<CronJob>> {
        Ok(self.store.load()?.sorted_jobs())
    }

    pub fn get_job(&self, id: &str) -> CronResult<Option<CronJob>> {
        Ok(self.store.load()?.jobs.into_iter().find(|j| j.id == id))
    }

    pub fn delete_job(&mut self, id: &str) -> CronResult<CronJob> {
        let mut file = self.store.load()?;
        let removed = self
            .store
            .remove(&mut file, id)?
            .ok_or_else(|| CronError::NotFound(id.to_string()))?;
        self.emit(
            "cron_deleted",
            json!({"job_id": removed.id, "reason": "deleted"}),
        );
        Ok(removed)
    }

    pub fn next_fire_at(&self) -> CronResult<Option<i64>> {
        Ok(self.list_jobs()?.first().map(|job| job.next_run_at))
    }

    pub fn next_fire_for(&self, id: &str) -> CronResult<Option<i64>> {
        Ok(self.get_job(id)?.map(|job| job.next_run_at))
    }

    /// Refresh the inactivity timestamp for a claimed occurrence.
    pub fn heartbeat(&self, job_id: &str, scheduled_instant: i64) -> CronResult<()> {
        let now = self.clock.now_ms();
        self.ledger.touch(job_id, scheduled_instant, now)
    }

    /// Run the watchdog over claimed occurrences (exposed for tests/supervisors).
    pub fn expire_watchdog(&self) -> CronResult<Vec<Occurrence>> {
        let now = self.clock.now_ms();
        self.ledger.expire_inactive(
            now,
            self.config.inactivity_timeout_ms,
            self.config.script_timeout_ms,
        )
    }

    /// Validate/add helper for callers holding a raw schedule string.
    pub fn schedule_for(job: &CronJob) -> CronResult<ParsedSchedule> {
        job.parsed_schedule()
    }

    /// Run one due-job pass; acquires the per-home tick lock (headless refuses).
    pub fn tick(&mut self) -> CronResult<CronTickReport> {
        crate::service_tick::tick(self)
    }

    pub(crate) fn acquire_tick_lock(&self, now_ms: i64) -> CronResult<TickLock> {
        TickLock::acquire(&self.home, &self.owner, now_ms)
    }

    pub(crate) fn save_file(&self, file: &CronFile) -> CronResult<()> {
        self.store.save(file)
    }
}
