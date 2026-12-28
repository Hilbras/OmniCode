//! Automation run execution and settlement (split from
//! `automation_service.rs` to keep files small).

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::CronResult;
use crate::automation::{
    Automation, AutomationAction, AutomationOutcome, AutomationPromptRequest, AutomationStatus,
    AutomationTrigger, bound_output, event_prompt_text, run_session_id, trigger_next_due,
};
use crate::automation_service::{AutomationRunRecord, AutomationService, AutomationTickReport};
use crate::automation_shell::run_shell;
use crate::automation_store::{AutomationFile, AutomationStore};
use crate::limits::{AUTOMATION_LATE_AFTER_MS, AUTOMATION_MAX_ATTEMPTS, AUTOMATION_RETRY_DELAY_MS};

pub(crate) struct EventData {
    pub(crate) server: String,
    pub(crate) event: String,
    pub(crate) data: Value,
}

pub(crate) enum ActionOutcome {
    Success {
        output: String,
        session_id: Option<String>,
    },
    Failure {
        error: String,
    },
}

impl AutomationService {
    pub(crate) fn run_one(
        &self,
        store: &AutomationStore,
        file: &mut AutomationFile,
        report: &mut AutomationTickReport,
        idx: usize,
        now: i64,
        event: Option<&EventData>,
    ) -> CronResult<()> {
        let automation = file.automations[idx].clone();
        let run_number = automation.run_count.saturating_add(1);
        let due = automation.next_due_at.unwrap_or(now);
        let late = event.is_none() && now.saturating_sub(due) > AUTOMATION_LATE_AFTER_MS;
        let result = self.execute(&automation, run_number, event);
        let mut updated = automation.clone();
        updated.updated_at = now;
        updated.last_run_at = Some(now);
        match result {
            ActionOutcome::Success { output, session_id } => {
                updated.run_count = run_number;
                updated.attempts = 0;
                updated.retry_at = None;
                let outcome = if late {
                    AutomationOutcome::Late
                } else {
                    AutomationOutcome::Fired
                };
                updated.last_outcome = Some(outcome);
                updated.last_output = Some(bound_output(&output));
                if event.is_none() {
                    advance_after_run(&mut updated, due, now)?;
                }
                store.upsert(file, updated.clone())?;
                self.emit_outcome(&updated, run_number, outcome, &output, session_id.clone());
                report.runs.push(AutomationRunRecord {
                    automation_id: updated.id.clone(),
                    name: updated.name.clone(),
                    run: run_number,
                    outcome,
                    session_id,
                    output: Some(output),
                    error: None,
                    next_due_at: updated.next_due_at,
                });
            }
            ActionOutcome::Failure { error } => {
                updated.attempts = automation.attempts.saturating_add(1);
                let retry = event.is_none() && updated.attempts < AUTOMATION_MAX_ATTEMPTS;
                updated.last_outcome = Some(AutomationOutcome::Failed);
                updated.last_output = Some(bound_output(&format!("error: {error}")));
                if retry {
                    updated.retry_at = Some(now.saturating_add(AUTOMATION_RETRY_DELAY_MS));
                } else {
                    updated.run_count = run_number;
                    updated.attempts = 0;
                    updated.retry_at = None;
                    if event.is_none() {
                        advance_after_run(&mut updated, due, now)?;
                    }
                }
                store.upsert(file, updated.clone())?;
                self.emit_outcome(
                    &updated,
                    run_number,
                    AutomationOutcome::Failed,
                    &error,
                    None,
                );
                report.runs.push(AutomationRunRecord {
                    automation_id: updated.id.clone(),
                    name: updated.name.clone(),
                    run: run_number,
                    outcome: AutomationOutcome::Failed,
                    session_id: None,
                    output: None,
                    error: Some(error),
                    next_due_at: updated.next_due_at,
                });
            }
        }
        Ok(())
    }

    fn emit_outcome(
        &self,
        automation: &Automation,
        run: u32,
        outcome: AutomationOutcome,
        output_or_error: &str,
        session_id: Option<String>,
    ) {
        let (output, error) = match outcome {
            AutomationOutcome::Failed | AutomationOutcome::Disabled => {
                (None, Some(output_or_error.to_string()))
            }
            _ => (Some(output_or_error.to_string()), None),
        };
        self.emit(
            "automation_outcome",
            json!({
                "automation_id": automation.id,
                "name": automation.name,
                "run": run,
                "outcome": outcome.as_str(),
                "action": automation.action_summary(),
                "session_id": session_id,
                "output": output,
                "error": error,
                "next_due_at": automation.next_due_at,
            }),
        );
    }

    fn execute(
        &self,
        automation: &Automation,
        run_number: u32,
        event: Option<&EventData>,
    ) -> ActionOutcome {
        match &automation.action {
            AutomationAction::Prompt { prompt, to } => {
                let mut session_id = None;
                let mut subagent = None;
                let mut model = None;
                let mut run_session = None;
                if let Some(to) = to {
                    if let Some(session) = &to.session {
                        session_id = Some(session.clone());
                    } else if let Some(sub) = &to.subagent {
                        subagent = Some(sub.clone());
                        model = to.model.clone();
                        run_session = Some(run_session_id(&automation.id, run_number));
                    }
                }
                if session_id.is_none() && subagent.is_none() {
                    session_id = automation.author_session_id.clone();
                }
                let text = match event {
                    Some(event) => {
                        event_prompt_text(prompt, &event.server, &event.event, &event.data)
                    }
                    None => prompt.clone(),
                };
                let request = AutomationPromptRequest {
                    automation_id: automation.id.clone(),
                    name: automation.name.clone(),
                    run: run_number,
                    prompt: text,
                    session_id,
                    subagent,
                    model,
                    run_session_id: run_session,
                    directory: automation.directory.clone(),
                    event: event
                        .map(|e| json!({"server": e.server, "event": e.event, "data": e.data})),
                };
                match self.host.prompt(&request) {
                    Ok(result) => {
                        let session = if result.session_id.is_empty() {
                            request
                                .run_session_id
                                .clone()
                                .or(request.session_id.clone())
                                .unwrap_or_default()
                        } else {
                            result.session_id
                        };
                        ActionOutcome::Success {
                            output: result.output,
                            session_id: Some(session),
                        }
                    }
                    Err(error) => ActionOutcome::Failure { error },
                }
            }
            AutomationAction::Shell { command } => {
                let dir = automation
                    .directory
                    .as_deref()
                    .map(PathBuf::from)
                    .unwrap_or_else(|| self.home.clone());
                if !dir.is_dir() {
                    return ActionOutcome::Failure {
                        error: format!("directory does not exist: {}", dir.display()),
                    };
                }
                match run_shell(command, &dir, automation.timeout_ms) {
                    Ok(outcome) if outcome.exit_code == Some(0) => ActionOutcome::Success {
                        output: outcome.output,
                        session_id: None,
                    },
                    Ok(outcome) => ActionOutcome::Failure {
                        error: format!(
                            "shell exited with {}: {}",
                            outcome
                                .exit_code
                                .map(|c| c.to_string())
                                .unwrap_or_else(|| "signal".into()),
                            outcome.output
                        ),
                    },
                    Err(error) => ActionOutcome::Failure { error },
                }
            }
            AutomationAction::Code { .. } => ActionOutcome::Failure {
                error: "code action unavailable: CodeMode (W5-08)".into(),
            },
        }
    }
}

fn advance_after_run(automation: &mut Automation, due: i64, now: i64) -> CronResult<()> {
    if matches!(automation.trigger, AutomationTrigger::Event { .. }) {
        return Ok(());
    }
    let next = trigger_next_due(
        &automation.trigger,
        due,
        now,
        automation.timezone.as_deref(),
    )?;
    if let Some(next) = next
        && automation.expires_at.is_none_or(|exp| next <= exp)
    {
        automation.next_due_at = Some(next);
    } else {
        automation.next_due_at = None;
        automation.status = AutomationStatus::Done;
    }
    if matches!(automation.trigger, AutomationTrigger::At { .. }) {
        automation.next_due_at = None;
        automation.status = AutomationStatus::Done;
    }
    Ok(())
}
