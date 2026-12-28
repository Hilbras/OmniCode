//! SDK runtime wiring for cron jobs and automations (spec 0020d): host ports
//! backed by the session's durable `cron.json`/`automations.json`, fire prompt
//! injection events, and deterministic automation run sessions.

use std::sync::Arc;

use omnicode_config::Config;
use omnicode_cron::{
    AutomationConfig, AutomationEvent, Clock, CronConfig, CronFire, CronJob, CronService,
    CronTickReport, FireDispatcher, LEADER_LEASE_TTL_MS, NewJob, format_schedule_time, is_stale,
    parse_schedule, system_clock,
};
use omnicode_tools::{CronCreateRequest, CronJobView, CronPort};
use serde_json::json;

use crate::errors::{SdkError, SdkResult};

pub use crate::cron_runtime_automation::{
    automation_port, automation_port_with_clock, tick_automations, tick_automations_with_clock,
    trigger_automation_event_with_clock,
};

use crate::session::SessionHandle;

pub(crate) fn owner_id() -> String {
    format!("sdk-{}", std::process::id())
}

/// Resolve the cron runtime config from `[cron]` + env overrides.
pub fn cron_config_for(config: &Config) -> CronConfig {
    let resolved = config.cron.resolve();
    CronConfig {
        disabled: resolved.disabled,
        inactivity_timeout_ms: resolved.inactivity_timeout_ms,
        script_timeout_ms: resolved.script_timeout_ms,
        grace_minutes: resolved.grace_minutes,
        catch_up_missed: resolved.catch_up_missed,
        no_jitter: resolved.no_jitter,
        no_stale: resolved.no_stale,
        timezone: resolved.timezone,
        headless: false,
    }
}

/// Resolve the automation runtime config from `[automation]` + env overrides.
pub fn automation_config_for(config: &Config) -> AutomationConfig {
    let resolved = config.automation.resolve();
    let timezone = resolved.timezone.or_else(|| config.cron.resolve().timezone);
    AutomationConfig {
        enabled: resolved.enabled,
        timezone,
        max_parallel_jobs: resolved.max_parallel_jobs,
        leader_ttl_ms: LEADER_LEASE_TTL_MS,
    }
}

fn cron_event_sink(handle: &SessionHandle) -> Arc<dyn Fn(omnicode_cron::CronEvent) + Send + Sync> {
    let handle = handle.clone();
    Arc::new(move |event: omnicode_cron::CronEvent| {
        let _ = handle.append_event(event.kind, event.payload);
    })
}

pub(crate) fn automation_event_sink(
    handle: &SessionHandle,
) -> Arc<dyn Fn(AutomationEvent) + Send + Sync> {
    let handle = handle.clone();
    Arc::new(move |event: AutomationEvent| {
        let _ = handle.append_event(event.kind, event.payload);
    })
}

fn build_cron_service(
    handle: &SessionHandle,
    config: &Config,
    clock: Arc<dyn Clock>,
    dispatcher: FireDispatcher,
) -> CronService {
    CronService::new(
        handle.home(),
        &handle.id(),
        cron_config_for(config),
        clock,
        owner_id(),
        dispatcher,
    )
    .with_event_sink(cron_event_sink(handle))
}

fn job_view(job: &CronJob, now_ms: i64, cfg: &CronConfig) -> CronJobView {
    let tz = job.timezone.as_deref().or(cfg.timezone.as_deref());
    CronJobView {
        id: job.id.clone(),
        cron: job.schedule.clone(),
        human_schedule: job.human_schedule(),
        prompt: job.prompt.clone(),
        next_fire_at: Some(format_schedule_time(job.next_run_at, tz)),
        recurring: job.recurring,
        created_at: job.created_at,
        stale: is_stale(job.created_at, now_ms, cfg.no_stale),
    }
}

fn cron_error_message(err: omnicode_cron::CronError, schedule: &str) -> String {
    use omnicode_cron::CronError;
    match err {
        CronError::Disabled => "Cron scheduling is disabled (OMNICODE_DISABLE_CRON=1).".into(),
        CronError::CapReached(max) => {
            format!("Cron job cap reached (max {max} per session).")
        }
        CronError::PromptTooLarge { max, got } => {
            format!("Prompt exceeds {max} bytes (got {got}).")
        }
        CronError::InvalidCron(msg) => format!("Invalid cron expression: {msg}"),
        CronError::InvalidSchedule(msg) if msg.contains("no future fire time") => format!(
            "Cron expression {} has no fire within 5 years; refusing to schedule.",
            serde_json::to_string(schedule).unwrap_or_else(|_| format!("{schedule:?}"))
        ),
        CronError::InvalidSchedule(msg) => format!("Invalid schedule: {msg}"),
        other => other.to_string(),
    }
}

struct SessionCronAdapter {
    handle: SessionHandle,
    config: Config,
    clock: Arc<dyn Clock>,
}

impl SessionCronAdapter {
    fn service(&self) -> CronService {
        let dispatcher: FireDispatcher = Arc::new(|_| Ok(()));
        build_cron_service(&self.handle, &self.config, self.clock.clone(), dispatcher)
    }
}

impl CronPort for SessionCronAdapter {
    fn create(&self, request: CronCreateRequest) -> Result<CronJobView, String> {
        let cfg = cron_config_for(&self.config);
        let now = self.clock.now_ms();
        if !request.recurring
            && let Ok(parsed) = parse_schedule(&request.cron, cfg.timezone.as_deref())
            && let Some(ideal) = parsed.next_ideal_after(now, now)
            && ideal.saturating_sub(now) > 350 * 86_400_000
        {
            let tz = parsed
                .timezone()
                .map(str::to_string)
                .or_else(|| cfg.timezone.clone());
            return Err(format!(
                "One-shot cron {} would not fire until {} (more than a year out). If you meant \"today\" or a near date, the pinned day/month has already passed this year — pick a future date or use wildcards.",
                serde_json::to_string(&request.cron).unwrap_or_default(),
                format_schedule_time(ideal, tz.as_deref())
            ));
        }
        let mut service = self.service();
        let job = service
            .add_job(NewJob::new(request.cron.clone(), request.prompt).recurring(request.recurring))
            .map_err(|err| cron_error_message(err, &request.cron))?;
        Ok(job_view(&job, now, &cfg))
    }

    fn list(&self) -> Result<Vec<CronJobView>, String> {
        let service = self.service();
        let cfg = cron_config_for(&self.config);
        let now = self.clock.now_ms();
        let jobs = service.list_jobs().map_err(|e| e.to_string())?;
        Ok(jobs.iter().map(|job| job_view(job, now, &cfg)).collect())
    }

    fn delete(&self, job_id: &str) -> Result<bool, String> {
        let mut service = self.service();
        match service.delete_job(job_id) {
            Ok(_) => Ok(true),
            Err(omnicode_cron::CronError::NotFound(_)) => Ok(false),
            Err(err) => Err(err.to_string()),
        }
    }

    fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }
}

/// Host cron port for one SDK session (tools create/list/delete durable jobs).
pub fn cron_port(handle: &SessionHandle, config: &Config) -> Arc<dyn CronPort> {
    cron_port_with_clock(handle, config, system_clock())
}

pub fn cron_port_with_clock(
    handle: &SessionHandle,
    config: &Config,
    clock: Arc<dyn Clock>,
) -> Arc<dyn CronPort> {
    Arc::new(SessionCronAdapter {
        handle: handle.clone(),
        config: config.clone(),
        clock,
    })
}

/// Fire all due cron jobs for this session: each fire injects a synthetic
/// `prompt_submitted` event carrying the `<cron-fire>` envelope and origin so
/// the next model turn sees it (own `cron-<job_id>` session / skip_memory
/// metadata preserved on the event).
pub fn tick_session_with_clock(
    handle: &SessionHandle,
    config: &Config,
    clock: Arc<dyn Clock>,
) -> SdkResult<CronTickReport> {
    let dispatch_handle = handle.clone();
    let dispatcher: FireDispatcher = Arc::new(move |fire: CronFire| {
        let payload = json!({
            "text": fire.envelope,
            "synthetic": true,
            "source": "cron",
            "origin": fire.origin,
            "job_id": fire.job_id,
            "scheduled_instant": fire.scheduled_instant,
            "coalesced_count": fire.coalesced_count,
            "stale": fire.stale,
            "session_id": fire.session_id,
            "owner_session_id": fire.owner_session_id,
            "skip_memory": fire.skip_memory,
        });
        dispatch_handle
            .append_event("prompt_submitted", payload)
            .map(|_| ())
            .map_err(|e| e.message)
    });
    let mut service = build_cron_service(handle, config, clock, dispatcher);
    service.tick().map_err(|e| SdkError::runtime(e.to_string()))
}

pub fn tick_session(handle: &SessionHandle, config: &Config) -> SdkResult<CronTickReport> {
    tick_session_with_clock(handle, config, system_clock())
}

/// Tick cron + automations for a prompt turn (errors are logged, never fatal).
pub(crate) fn tick_all(handle: &SessionHandle, config: &Config, cwd: &std::path::Path) {
    if let Err(err) = tick_session(handle, config) {
        tracing::warn!(error = %err, "cron tick failed");
    }
    if let Err(err) = tick_automations(handle, config, cwd) {
        tracing::warn!(error = %err, "automation tick failed");
    }
}

/// Attach the session cron/automation ports to an agent config.
pub(crate) fn apply_ports(
    agent_config: &mut omnicode_agent::AgentConfig,
    handle: &SessionHandle,
    config: &Config,
    cwd: &std::path::Path,
) {
    agent_config.cron_port = Some(cron_port(handle, config));
    agent_config.automation_port = Some(automation_port(handle, config, cwd));
}
