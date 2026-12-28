//! Automation CRUD + author matching (split from `automation_service.rs`).

use serde_json::{Value, json};

use crate::automation::{
    AuthorContext, Automation, AutomationCreateRequest, AutomationStatus, AutomationTrigger,
    resolve_at, trigger_first_due, trigger_next_due, trigger_timezone, validate_action,
};
use crate::automation_service::AutomationService;
use crate::automation_store::{AutomationFile, derive_automation_id};
use crate::expr::resolve_timezone;
use crate::schedule::parse_duration;
use crate::{CronError, CronResult};

impl AutomationService {
    pub fn create(&self, request: AutomationCreateRequest) -> CronResult<Automation> {
        if !self.config.enabled {
            return Err(CronError::AutomationsDisabled);
        }
        let name = request.name.trim().to_string();
        if name.is_empty() || name.chars().count() > 200 {
            return Err(CronError::InvalidAutomation(
                "name must be non-empty and at most 200 characters".into(),
            ));
        }
        validate_action(&request.action)?;
        let timezone = trigger_timezone(
            &request.trigger,
            request
                .timezone
                .as_deref()
                .or(self.config.timezone.as_deref()),
        );
        if let Some(name) = timezone.as_deref() {
            resolve_timezone(Some(name))?;
        }
        let now = self.clock.now_ms();
        let first_due = trigger_first_due(&request.trigger, now, timezone.as_deref())?;
        let expires_at = match request.expires.as_deref() {
            Some(raw) => Some(resolve_at(raw, now, timezone.as_deref(), None)?),
            None => None,
        };
        let timeout_ms =
            match request.timeout.as_deref() {
                Some(raw) => Some(parse_duration(raw).filter(|ms| *ms > 0).ok_or_else(|| {
                    CronError::InvalidAutomation(format!("invalid timeout: {raw}"))
                })?),
                None => None,
            };
        let store = self.store();
        let mut file = store.load()?;
        let seq = file.next_seq.saturating_add(1);
        let mut counter = 0u64;
        let id = loop {
            let candidate = derive_automation_id(seq, counter);
            if !file.automations.iter().any(|a| a.id == candidate) {
                break candidate;
            }
            counter = counter.saturating_add(1);
            if counter > 1024 {
                return Err(CronError::InvalidAutomation(
                    "could not derive a unique automation id".into(),
                ));
            }
        };
        let (status, next_due_at) = match first_due {
            Some(due) if expires_at.is_none_or(|exp| due <= exp) => {
                (AutomationStatus::Active, Some(due))
            }
            Some(_) => (AutomationStatus::Done, None),
            None if matches!(request.trigger, AutomationTrigger::Event { .. }) => {
                (AutomationStatus::Active, None)
            }
            None => (AutomationStatus::Done, None),
        };
        let directory = request
            .directory
            .map(|d| d.trim().to_string())
            .filter(|d| !d.is_empty());
        let automation = Automation {
            id,
            name,
            author_session_id: request.author_session_id,
            author_agent: request.author_agent,
            directory,
            trigger: request.trigger,
            action: request.action,
            timezone,
            expires_at,
            timeout_ms,
            status,
            next_due_at,
            retry_at: None,
            attempts: 0,
            run_count: 0,
            last_run_at: None,
            last_outcome: None,
            last_output: None,
            state: request.state.unwrap_or(Value::Null),
            created_at: now,
            updated_at: now,
        };
        file.next_seq = seq;
        file.automations.push(automation.clone());
        store.save(&file)?;
        self.emit(
            "automation_created",
            json!({
                "automation_id": automation.id,
                "name": automation.name,
                "status": automation.status,
                "trigger": automation.trigger,
                "action": automation.action,
                "next_due_at": automation.next_due_at,
            }),
        );
        Ok(automation)
    }

    fn authorized<'a>(
        &self,
        file: &'a AutomationFile,
        id: &str,
        viewer: Option<&AuthorContext>,
    ) -> CronResult<&'a Automation> {
        let automation = file
            .automations
            .iter()
            .find(|a| a.id == id)
            .ok_or_else(|| CronError::AutomationNotFound(id.to_string()))?;
        if !automation.author_matches(viewer) {
            return Err(CronError::AutomationUnauthorized(id.to_string()));
        }
        Ok(automation)
    }

    pub fn pause(&self, id: &str, viewer: Option<&AuthorContext>) -> CronResult<Automation> {
        let store = self.store();
        let mut file = store.load()?;
        self.authorized(&file, id, viewer)?;
        let now = self.clock.now_ms();
        let automation = {
            let current = file
                .automations
                .iter_mut()
                .find(|a| a.id == id)
                .ok_or_else(|| CronError::AutomationNotFound(id.to_string()))?;
            if current.status == AutomationStatus::Active {
                current.status = AutomationStatus::Paused;
                current.updated_at = now;
            }
            current.clone()
        };
        store.upsert(&mut file, automation.clone())?;
        self.emit(
            "automation_updated",
            json!({
                "automation_id": automation.id,
                "change": "paused",
                "status": automation.status,
            }),
        );
        Ok(automation)
    }

    pub fn resume(&self, id: &str, viewer: Option<&AuthorContext>) -> CronResult<Automation> {
        let store = self.store();
        let mut file = store.load()?;
        self.authorized(&file, id, viewer)?;
        let now = self.clock.now_ms();
        let current = file
            .automations
            .iter()
            .find(|a| a.id == id)
            .cloned()
            .ok_or_else(|| CronError::AutomationNotFound(id.to_string()))?;
        if current.status == AutomationStatus::Done {
            return Err(CronError::InvalidAutomation(
                "cannot resume a completed automation".into(),
            ));
        }
        let mut automation = current;
        if automation.status == AutomationStatus::Paused {
            automation.status = AutomationStatus::Active;
            automation.retry_at = None;
            automation.attempts = 0;
            automation.updated_at = now;
            if let (Some(due), AutomationTrigger::Every { .. } | AutomationTrigger::Cron { .. }) =
                (automation.next_due_at, &automation.trigger)
                && due <= now
            {
                automation.next_due_at = trigger_next_due(
                    &automation.trigger,
                    due,
                    now,
                    automation.timezone.as_deref(),
                )?;
            }
        }
        store.upsert(&mut file, automation.clone())?;
        self.emit(
            "automation_updated",
            json!({
                "automation_id": automation.id,
                "change": "resumed",
                "status": automation.status,
            }),
        );
        Ok(automation)
    }

    pub fn delete(&self, id: &str, viewer: Option<&AuthorContext>) -> CronResult<bool> {
        let store = self.store();
        let mut file = store.load()?;
        let Some(existing) = file.automations.iter().find(|a| a.id == id).cloned() else {
            return Ok(false);
        };
        if !existing.author_matches(viewer) {
            return Err(CronError::AutomationUnauthorized(id.to_string()));
        }
        file.automations.retain(|a| a.id != id);
        store.save(&file)?;
        self.emit(
            "automation_deleted",
            json!({"automation_id": existing.id, "name": existing.name}),
        );
        Ok(true)
    }
}
