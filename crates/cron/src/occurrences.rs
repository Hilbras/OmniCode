//! Executions ledger (`cron-executions.json`): each `(job_id, scheduled_instant)`
//! occurrence is claimed before dispatch, marked fired once, and blocks a
//! second fire for the same scheduled instant. Also owns the inactivity/script
//! watchdog decisions and stale-claim expiry.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::limits::{CRON_EXECUTIONS_FILE, MAX_OCCURRENCES, claim_ttl_ms};
use crate::{CronError, CronResult};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OccurrenceStatus {
    Claimed,
    Fired,
    Failed,
    TimedOut,
}

impl OccurrenceStatus {
    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            OccurrenceStatus::Fired | OccurrenceStatus::Failed | OccurrenceStatus::TimedOut
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Occurrence {
    pub job_id: String,
    /// Scheduled slot (jittered `next_run_at`); part of the ledger identity.
    pub scheduled_instant: i64,
    pub status: OccurrenceStatus,
    #[serde(default)]
    pub claimed_by: Option<String>,
    #[serde(default)]
    pub claimed_at: Option<i64>,
    #[serde(default)]
    pub claim_expires_at: Option<i64>,
    #[serde(default)]
    pub last_activity_at: Option<i64>,
    #[serde(default)]
    pub fired_at: Option<i64>,
    #[serde(default)]
    pub completed_at: Option<i64>,
    #[serde(default)]
    pub error: Option<String>,
}

impl Occurrence {
    fn claimed(job_id: &str, slot: i64, owner: &str, now_ms: i64, ttl_ms: Option<i64>) -> Self {
        Self {
            job_id: job_id.to_string(),
            scheduled_instant: slot,
            status: OccurrenceStatus::Claimed,
            claimed_by: Some(owner.to_string()),
            claimed_at: Some(now_ms),
            claim_expires_at: ttl_ms.map(|ttl| now_ms.saturating_add(ttl)),
            last_activity_at: Some(now_ms),
            fired_at: None,
            completed_at: None,
            error: None,
        }
    }
}

/// Result of trying to claim one scheduled occurrence.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimOutcome {
    /// Claimed/owned by the caller and safe to dispatch once.
    Claimed(Occurrence),
    /// Another live owner still holds the claim (TTL not expired).
    Held(Occurrence),
    /// Already terminal (fired/failed/timed-out): never fire a second time.
    AlreadyTerminal(Occurrence),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchdogDecision {
    Alive,
    InactivityExpired,
    ScriptTimeout,
    ClaimExpired,
}

impl WatchdogDecision {
    pub fn reason(self) -> Option<&'static str> {
        match self {
            WatchdogDecision::Alive => None,
            WatchdogDecision::InactivityExpired => Some("inactivity watchdog expired"),
            WatchdogDecision::ScriptTimeout => Some("script watchdog timeout"),
            WatchdogDecision::ClaimExpired => Some("claim TTL expired"),
        }
    }
}

/// Pure watchdog decision for one claimed occurrence at `now_ms`.
pub fn evaluate_watchdog(
    occurrence: &Occurrence,
    now_ms: i64,
    inactivity_timeout_ms: i64,
    script_timeout_ms: i64,
) -> WatchdogDecision {
    if occurrence.status != OccurrenceStatus::Claimed {
        return WatchdogDecision::Alive;
    }
    if script_timeout_ms > 0
        && occurrence
            .claimed_at
            .is_some_and(|at| now_ms.saturating_sub(at) >= script_timeout_ms)
    {
        return WatchdogDecision::ScriptTimeout;
    }
    if inactivity_timeout_ms > 0 {
        let last = occurrence
            .last_activity_at
            .or(occurrence.claimed_at)
            .unwrap_or(now_ms);
        if now_ms.saturating_sub(last) >= inactivity_timeout_ms {
            return WatchdogDecision::InactivityExpired;
        }
    }
    if occurrence
        .claim_expires_at
        .is_some_and(|expires| now_ms >= expires)
    {
        return WatchdogDecision::ClaimExpired;
    }
    WatchdogDecision::Alive
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
struct OccurrenceFile {
    #[serde(default = "default_version")]
    version: u32,
    #[serde(default)]
    occurrences: Vec<Occurrence>,
}

fn default_version() -> u32 {
    1
}

/// Durable per-session executions ledger.
#[derive(Debug, Clone)]
pub struct OccurrenceLedger {
    path: PathBuf,
}

impl OccurrenceLedger {
    pub fn new(home: &Path, session_id: &str) -> Self {
        Self {
            path: home
                .join("sessions")
                .join(session_id)
                .join(CRON_EXECUTIONS_FILE),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn load(&self) -> CronResult<OccurrenceFile> {
        let raw = match std::fs::read_to_string(&self.path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(OccurrenceFile::default());
            }
            Err(err) => return Err(CronError::Io(err)),
        };
        Ok(serde_json::from_str(&raw)?)
    }

    fn save(&self, file: &mut OccurrenceFile) -> CronResult<()> {
        // Bound terminal growth; active claims are never dropped.
        let terminal: Vec<usize> = file
            .occurrences
            .iter()
            .enumerate()
            .filter(|(_, o)| o.status.is_terminal())
            .map(|(i, _)| i)
            .collect();
        if terminal.len() > MAX_OCCURRENCES {
            let drop_count = terminal.len() - MAX_OCCURRENCES;
            let mut dropped = 0usize;
            file.occurrences.retain(|o| {
                if dropped < drop_count && o.status.is_terminal() {
                    dropped += 1;
                    false
                } else {
                    true
                }
            });
        }
        file.version = 1;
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

    pub fn list(&self) -> CronResult<Vec<Occurrence>> {
        Ok(self.load()?.occurrences)
    }

    pub fn get(&self, job_id: &str, scheduled_instant: i64) -> CronResult<Option<Occurrence>> {
        Ok(self
            .load()?
            .occurrences
            .into_iter()
            .find(|o| o.job_id == job_id && o.scheduled_instant == scheduled_instant))
    }

    /// Claim one occurrence for `owner`. Once a claim exists the occurrence is
    /// never reclaimed: it may already have had side effects. A crashed claim is
    /// converged to terminal by the watchdog (`expire_inactive`), never replayed.
    pub fn claim(
        &self,
        job_id: &str,
        scheduled_instant: i64,
        owner: &str,
        now_ms: i64,
        inactivity_timeout_ms: i64,
    ) -> CronResult<ClaimOutcome> {
        let mut file = self.load()?;
        let ttl = claim_ttl_ms(inactivity_timeout_ms);
        if let Some(existing) = file
            .occurrences
            .iter()
            .find(|o| o.job_id == job_id && o.scheduled_instant == scheduled_instant)
        {
            if existing.status.is_terminal() {
                return Ok(ClaimOutcome::AlreadyTerminal(existing.clone()));
            }
            return Ok(ClaimOutcome::Held(existing.clone()));
        }
        let occurrence = Occurrence::claimed(job_id, scheduled_instant, owner, now_ms, ttl);
        file.occurrences.push(occurrence.clone());
        self.save(&mut file)?;
        Ok(ClaimOutcome::Claimed(occurrence))
    }

    /// Mark one occurrence fired (terminal — blocks any second fire).
    pub fn mark_fired(&self, job_id: &str, scheduled_instant: i64, now_ms: i64) -> CronResult<()> {
        let mut file = self.load()?;
        if let Some(occ) = file
            .occurrences
            .iter_mut()
            .find(|o| o.job_id == job_id && o.scheduled_instant == scheduled_instant)
        {
            occ.status = OccurrenceStatus::Fired;
            occ.fired_at = Some(now_ms);
            occ.completed_at = Some(now_ms);
            occ.last_activity_at = Some(now_ms);
            self.save(&mut file)?;
        }
        Ok(())
    }

    /// Mark one occurrence failed (terminal — does not refire the same slot).
    pub fn mark_failed(
        &self,
        job_id: &str,
        scheduled_instant: i64,
        now_ms: i64,
        error: &str,
    ) -> CronResult<()> {
        let mut file = self.load()?;
        if let Some(occ) = file
            .occurrences
            .iter_mut()
            .find(|o| o.job_id == job_id && o.scheduled_instant == scheduled_instant)
        {
            occ.status = OccurrenceStatus::Failed;
            occ.completed_at = Some(now_ms);
            occ.last_activity_at = Some(now_ms);
            occ.error = Some(error.to_string());
            self.save(&mut file)?;
        }
        Ok(())
    }

    /// Update the last-activity timestamp for a claimed occurrence (heartbeat).
    pub fn touch(&self, job_id: &str, scheduled_instant: i64, now_ms: i64) -> CronResult<()> {
        let mut file = self.load()?;
        if let Some(occ) = file
            .occurrences
            .iter_mut()
            .find(|o| o.job_id == job_id && o.scheduled_instant == scheduled_instant)
            && occ.status == OccurrenceStatus::Claimed
        {
            occ.last_activity_at = Some(now_ms);
            // Heartbeats keep the owner lease alive using the originally granted
            // TTL length; the script timeout still bounds total run time.
            if let (Some(claimed_at), Some(expires)) = (occ.claimed_at, occ.claim_expires_at) {
                let ttl = expires.saturating_sub(claimed_at).max(0);
                occ.claim_expires_at = Some(now_ms.saturating_add(ttl));
            }
            self.save(&mut file)?;
        }
        Ok(())
    }

    /// Mark watchdog-expired claimed occurrences timed-out; returns them so the
    /// service can clear pending slots and report skips.
    pub fn expire_inactive(
        &self,
        now_ms: i64,
        inactivity_timeout_ms: i64,
        script_timeout_ms: i64,
    ) -> CronResult<Vec<Occurrence>> {
        let mut file = self.load()?;
        let mut expired = Vec::new();
        for occ in &mut file.occurrences {
            let decision = evaluate_watchdog(occ, now_ms, inactivity_timeout_ms, script_timeout_ms);
            if let Some(reason) = decision.reason() {
                occ.status = OccurrenceStatus::TimedOut;
                occ.completed_at = Some(now_ms);
                occ.error = Some(reason.to_string());
                expired.push(occ.clone());
            }
        }
        if !expired.is_empty() {
            self.save(&mut file)?;
        }
        Ok(expired)
    }
}
