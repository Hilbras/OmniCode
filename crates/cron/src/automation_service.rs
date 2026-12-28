//! Durable automation service: CRUD, leader-lease tick, prompt/shell action
//! execution, deterministic run sessions, retries and lifecycle/outcome events.

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{Value, json};

use crate::automation::{
    Automation, AutomationHost, AutomationOutcome, AutomationStatus, AutomationTrigger,
};
use crate::automation_run::EventData;
use crate::automation_store::AutomationStore;
use crate::leases::LeaderLease;
use crate::limits::{DEFAULT_MAX_PARALLEL_JOBS, LEADER_LEASE_TTL_MS};
use crate::{CronError, CronResult};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationConfig {
    pub enabled: bool,
    pub timezone: Option<String>,
    pub max_parallel_jobs: usize,
    pub leader_ttl_ms: i64,
}

impl Default for AutomationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            timezone: None,
            max_parallel_jobs: DEFAULT_MAX_PARALLEL_JOBS,
            leader_ttl_ms: LEADER_LEASE_TTL_MS,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AutomationEvent {
    pub kind: &'static str,
    pub payload: Value,
}

pub type AutomationEventSink = Arc<dyn Fn(AutomationEvent) + Send + Sync>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AutomationRunRecord {
    pub automation_id: String,
    pub name: String,
    pub run: u32,
    pub outcome: AutomationOutcome,
    pub session_id: Option<String>,
    pub output: Option<String>,
    pub error: Option<String>,
    pub next_due_at: Option<i64>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AutomationTickReport {
    pub runs: Vec<AutomationRunRecord>,
    pub expired: Vec<String>,
    pub leader_held: bool,
}

pub struct AutomationService {
    pub(crate) home: PathBuf,
    pub(crate) config: AutomationConfig,
    pub(crate) clock: Arc<dyn crate::Clock>,
    pub(crate) owner: String,
    pub(crate) host: Arc<dyn AutomationHost>,
    pub(crate) event_sink: Option<AutomationEventSink>,
}

impl AutomationService {
    pub fn new(
        home: &std::path::Path,
        config: AutomationConfig,
        clock: Arc<dyn crate::Clock>,
        owner: impl Into<String>,
        host: Arc<dyn AutomationHost>,
    ) -> Self {
        Self {
            home: home.to_path_buf(),
            config,
            clock,
            owner: owner.into(),
            host,
            event_sink: None,
        }
    }

    pub fn with_event_sink(mut self, sink: AutomationEventSink) -> Self {
        self.event_sink = Some(sink);
        self
    }

    pub fn store(&self) -> AutomationStore {
        AutomationStore::new(&self.home)
    }

    pub fn list(&self) -> CronResult<Vec<Automation>> {
        self.store().list()
    }

    pub fn get(&self, id: &str) -> CronResult<Option<Automation>> {
        self.store().get(id)
    }

    pub(crate) fn emit(&self, kind: &'static str, payload: Value) {
        if let Some(sink) = &self.event_sink {
            sink(AutomationEvent { kind, payload });
        }
    }

    fn acquire_leader(&self, now: i64) -> CronResult<bool> {
        match LeaderLease::acquire(&self.home, &self.owner, now, self.config.leader_ttl_ms) {
            Ok(lease) => {
                lease.keep();
                Ok(true)
            }
            Err(CronError::LeaseHeld(_)) => Ok(false),
            Err(err) => Err(err),
        }
    }

    /// One timer/retry pass under the per-home leader lease.
    pub fn tick(&self) -> CronResult<AutomationTickReport> {
        let mut report = AutomationTickReport::default();
        if !self.config.enabled {
            return Ok(report);
        }
        let now = self.clock.now_ms();
        if !self.acquire_leader(now)? {
            report.leader_held = true;
            return Ok(report);
        }
        let store = self.store();
        let mut file = store.load()?;
        let mut expired_changed = false;
        for automation in &mut file.automations {
            if automation.status != AutomationStatus::Active {
                continue;
            }
            if let Some(expires) = automation.expires_at
                && now >= expires
            {
                automation.status = AutomationStatus::Done;
                automation.next_due_at = None;
                automation.retry_at = None;
                automation.last_outcome = Some(AutomationOutcome::Expired);
                automation.updated_at = now;
                report.expired.push(automation.id.clone());
                expired_changed = true;
                self.emit(
                    "automation_outcome",
                    json!({
                        "automation_id": automation.id,
                        "name": automation.name,
                        "run": automation.run_count,
                        "outcome": "expired",
                        "error": "automation expired",
                        "next_due_at": null,
                    }),
                );
            }
        }
        if expired_changed {
            store.save(&file)?;
        }
        let mut due: Vec<(i64, String)> = file
            .automations
            .iter()
            .filter(|a| a.status == AutomationStatus::Active)
            .filter_map(|a| ready_at(a, now).map(|due| (due, a.id.clone())))
            .collect();
        due.sort();
        due.truncate(self.config.max_parallel_jobs.max(1));
        for (_, id) in due {
            if let Some(idx) = file.automations.iter().position(|a| a.id == id) {
                self.run_one(&store, &mut file, &mut report, idx, now, None)?;
            }
        }
        Ok(report)
    }

    /// Dispatch active event-trigger automations matching `(server, event, args)`.
    pub fn trigger_event(
        &self,
        server: &str,
        event: &str,
        args: Option<Value>,
    ) -> CronResult<AutomationTickReport> {
        let mut report = AutomationTickReport::default();
        if !self.config.enabled {
            return Ok(report);
        }
        let now = self.clock.now_ms();
        if !self.acquire_leader(now)? {
            report.leader_held = true;
            return Ok(report);
        }
        let store = self.store();
        let mut file = store.load()?;
        let data = args.unwrap_or(Value::Null);
        let mut ids: Vec<String> = file
            .automations
            .iter()
            .filter(|a| a.status == AutomationStatus::Active)
            .filter(|a| a.expires_at.is_none_or(|exp| now < exp))
            .filter(|a| a.trigger.matches_event(server, event, Some(&data)))
            .map(|a| a.id.clone())
            .collect();
        ids.sort();
        ids.truncate(self.config.max_parallel_jobs.max(1));
        let event_data = EventData {
            server: server.to_string(),
            event: event.to_string(),
            data,
        };
        for id in ids {
            if let Some(idx) = file.automations.iter().position(|a| a.id == id) {
                self.run_one(&store, &mut file, &mut report, idx, now, Some(&event_data))?;
            }
        }
        Ok(report)
    }
}

fn ready_at(automation: &Automation, now: i64) -> Option<i64> {
    if automation.status != AutomationStatus::Active {
        return None;
    }
    if matches!(automation.trigger, AutomationTrigger::Event { .. }) {
        return None;
    }
    let due = automation.next_due_at?;
    match automation.retry_at {
        Some(retry_at) if retry_at <= now => Some(due),
        Some(_) => None,
        None if due <= now => Some(due),
        None => None,
    }
}
