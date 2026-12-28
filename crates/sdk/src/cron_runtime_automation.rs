//! SDK automation runtime (split from `cron_runtime.rs`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use omnicode_config::Config;
use omnicode_cron::{
    Automation, AutomationCreateRequest, AutomationHost, AutomationPromptRequest,
    AutomationPromptResult, AutomationService, AutomationTickReport, AutomationTrigger, Clock,
    format_schedule_time, system_clock,
};
use omnicode_tools::{AutomationCreateView, AutomationPort, AutomationView};
use serde_json::json;

use crate::cron_runtime::{automation_config_for, automation_event_sink, owner_id};
use crate::errors::{SdkError, SdkResult};
use crate::session::SessionHandle;

fn automation_view(automation: &Automation) -> AutomationView {
    AutomationView {
        id: automation.id.clone(),
        name: automation.name.clone(),
        status: automation.status.as_str().to_string(),
        trigger: automation.trigger_summary(),
        action: automation.action_summary(),
        next_due_at: automation
            .next_due_at
            .map(|ms| format_schedule_time(ms, automation.timezone.as_deref())),
        run_count: automation.run_count,
        last_outcome: automation.last_outcome.map(|o| o.as_str().to_string()),
        last_output: automation.last_output.clone(),
        author_session_id: automation.author_session_id.clone(),
    }
}

fn automation_error(err: omnicode_cron::CronError, id: &str) -> String {
    use omnicode_cron::CronError;
    match err {
        CronError::AutomationNotFound(_) => format!("No automation with id {id}."),
        CronError::AutomationUnauthorized(_) => {
            format!("Automation {id} belongs to another session.")
        }
        CronError::InvalidAutomation(msg) => format!("Invalid automation: {msg}"),
        other => other.to_string(),
    }
}

struct SessionAutomationAdapter {
    handle: SessionHandle,
    config: Config,
    clock: Arc<dyn Clock>,
    cwd: PathBuf,
}

struct UnavailableAutomationHost;

impl AutomationHost for UnavailableAutomationHost {}

impl SessionAutomationAdapter {
    fn service(&self) -> AutomationService {
        AutomationService::new(
            self.handle.home(),
            automation_config_for(&self.config),
            self.clock.clone(),
            owner_id(),
            Arc::new(UnavailableAutomationHost),
        )
        .with_event_sink(automation_event_sink(&self.handle))
    }

    fn viewer(&self) -> omnicode_cron::AuthorContext {
        omnicode_cron::AuthorContext {
            session_id: Some(self.handle.id()),
            agent: Some("main".to_string()),
        }
    }
}

impl AutomationPort for SessionAutomationAdapter {
    fn create(&self, view: AutomationCreateView) -> Result<AutomationView, String> {
        let trigger: AutomationTrigger =
            serde_json::from_value(view.trigger).map_err(|e| format!("Invalid trigger: {e}"))?;
        let action: omnicode_cron::AutomationAction =
            serde_json::from_value(view.action).map_err(|e| format!("Invalid action: {e}"))?;
        let meta = self.handle.meta();
        let directory = view.directory.or_else(|| {
            if meta.work_dir.trim().is_empty() {
                Some(self.cwd.display().to_string())
            } else {
                Some(meta.work_dir)
            }
        });
        let request = AutomationCreateRequest {
            name: view.name,
            trigger,
            action,
            directory,
            timezone: None,
            expires: view.expires,
            timeout: view.timeout,
            state: view.state,
            author_session_id: Some(self.handle.id()),
            author_agent: Some("main".to_string()),
        };
        let service = self.service();
        service
            .create(request)
            .map(|a| automation_view(&a))
            .map_err(|err| {
                use omnicode_cron::CronError;
                match err {
                    CronError::ActionUnavailable(msg) => {
                        format!("Automation action unavailable: {msg}")
                    }
                    CronError::InvalidAutomation(msg) => format!("Invalid automation: {msg}"),
                    other => other.to_string(),
                }
            })
    }

    fn list(&self) -> Result<Vec<AutomationView>, String> {
        self.service()
            .list()
            .map(|items| items.iter().map(automation_view).collect())
            .map_err(|e| e.to_string())
    }

    fn pause(&self, automation_id: &str) -> Result<AutomationView, String> {
        self.service()
            .pause(automation_id, Some(&self.viewer()))
            .map(|a| automation_view(&a))
            .map_err(|err| automation_error(err, automation_id))
    }

    fn resume(&self, automation_id: &str) -> Result<AutomationView, String> {
        self.service()
            .resume(automation_id, Some(&self.viewer()))
            .map(|a| automation_view(&a))
            .map_err(|err| automation_error(err, automation_id))
    }

    fn delete(&self, automation_id: &str) -> Result<bool, String> {
        self.service()
            .delete(automation_id, Some(&self.viewer()))
            .map_err(|err| automation_error(err, automation_id))
    }

    fn now_ms(&self) -> i64 {
        self.clock.now_ms()
    }
}

/// Host automation port for one SDK session.
pub fn automation_port(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
) -> Arc<dyn AutomationPort> {
    automation_port_with_clock(handle, config, cwd, system_clock())
}

pub fn automation_port_with_clock(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    clock: Arc<dyn Clock>,
) -> Arc<dyn AutomationPort> {
    Arc::new(SessionAutomationAdapter {
        handle: handle.clone(),
        config: config.clone(),
        clock,
        cwd: cwd.to_path_buf(),
    })
}

struct SdkAutomationHost {
    handle: SessionHandle,
    cwd: PathBuf,
}

impl SdkAutomationHost {
    fn target_handle(&self, request: &AutomationPromptRequest) -> Result<SessionHandle, String> {
        if let Some(run_id) = &request.run_session_id {
            let work_dir = request
                .directory
                .clone()
                .or_else(|| {
                    let wd = self.handle.meta().work_dir;
                    (!wd.trim().is_empty()).then_some(wd)
                })
                .unwrap_or_else(|| self.cwd.display().to_string());
            let title = format!("automation: {}", request.name);
            let meta = {
                let store = self
                    .handle
                    .store
                    .lock()
                    .map_err(|e| format!("session store lock: {e}"))?;
                store
                    .ensure_with_id_in(run_id, &title, &work_dir)
                    .map_err(|e| e.to_string())?
            };
            return Ok(SessionHandle::new(
                self.handle.store.clone(),
                meta,
                self.handle.options.clone(),
            ));
        }
        let target_id = request
            .session_id
            .clone()
            .unwrap_or_else(|| self.handle.id());
        if target_id == self.handle.id() {
            return Ok(self.handle.clone());
        }
        let meta = {
            let store = self
                .handle
                .store
                .lock()
                .map_err(|e| format!("session store lock: {e}"))?;
            store.open_session(&target_id).map_err(|e| e.to_string())?
        };
        Ok(SessionHandle::new(
            self.handle.store.clone(),
            meta,
            self.handle.options.clone(),
        ))
    }
}

impl AutomationHost for SdkAutomationHost {
    fn prompt(&self, request: &AutomationPromptRequest) -> Result<AutomationPromptResult, String> {
        let target = self.target_handle(request)?;
        target
            .append_event(
                "prompt_submitted",
                json!({
                    "text": request.prompt,
                    "synthetic": true,
                    "source": "automation",
                    "automation_id": request.automation_id,
                    "run": request.run,
                    "subagent": request.subagent,
                    "model": request.model,
                    "event": request.event,
                }),
            )
            .map_err(|e| e.message)?;
        let session_id = target.id();
        Ok(AutomationPromptResult {
            output: format!("Prompt queued for session {session_id}."),
            session_id,
        })
    }
}

fn automation_service(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    clock: Arc<dyn Clock>,
) -> AutomationService {
    AutomationService::new(
        handle.home(),
        automation_config_for(config),
        clock,
        owner_id(),
        Arc::new(SdkAutomationHost {
            handle: handle.clone(),
            cwd: cwd.to_path_buf(),
        }),
    )
    .with_event_sink(automation_event_sink(handle))
}

/// Run one due automation pass, firing prompt/shell actions and recording
/// lifecycle/outcome events on the session.
pub fn tick_automations_with_clock(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    clock: Arc<dyn Clock>,
) -> SdkResult<AutomationTickReport> {
    automation_service(handle, config, cwd, clock)
        .tick()
        .map_err(|e| SdkError::runtime(e.to_string()))
}

pub fn tick_automations(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
) -> SdkResult<AutomationTickReport> {
    tick_automations_with_clock(handle, config, cwd, system_clock())
}

/// Dispatch active event-trigger automations for `(server, event, args)`.
pub fn trigger_automation_event_with_clock(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
    server: &str,
    event: &str,
    args: Option<serde_json::Value>,
    clock: Arc<dyn Clock>,
) -> SdkResult<AutomationTickReport> {
    automation_service(handle, config, cwd, clock)
        .trigger_event(server, event, args)
        .map_err(|e| SdkError::runtime(e.to_string()))
}
