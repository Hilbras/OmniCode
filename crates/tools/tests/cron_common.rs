//! Shared fake cron/automation ports for tool tests.

#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use omnicode_tools::{
    AutomationCreateView, AutomationPort, AutomationView, CronCreateRequest, CronJobView, CronPort,
};

#[derive(Default)]
pub struct FakeCronPort {
    pub jobs: Mutex<Vec<CronJobView>>,
    pub created: Mutex<Vec<CronCreateRequest>>,
    pub deleted: Mutex<Vec<String>>,
    pub now_ms: Mutex<i64>,
    pub create_error: Mutex<Option<String>>,
    pub list_error: Mutex<Option<String>>,
}

impl FakeCronPort {
    pub fn new(now_ms: i64, jobs: Vec<CronJobView>) -> Arc<Self> {
        let port = Self {
            jobs: Mutex::new(jobs),
            now_ms: Mutex::new(now_ms),
            ..Self::default()
        };
        Arc::new(port)
    }

    pub fn job(id: &str, prompt: &str, created_at: i64) -> CronJobView {
        CronJobView {
            id: id.to_string(),
            cron: "*/5 * * * *".to_string(),
            human_schedule: "every 5 minutes".to_string(),
            prompt: prompt.to_string(),
            next_fire_at: Some("2026-01-01T12:05:00+00:00".to_string()),
            recurring: true,
            created_at,
            stale: false,
        }
    }
}

impl CronPort for FakeCronPort {
    fn create(&self, request: CronCreateRequest) -> Result<CronJobView, String> {
        if let Some(err) = self.create_error.lock().unwrap().clone() {
            return Err(err);
        }
        self.created.lock().unwrap().push(request.clone());
        let job = CronJobView {
            id: "deadbeef".to_string(),
            cron: request.cron,
            human_schedule: "every 5 minutes".to_string(),
            prompt: request.prompt,
            next_fire_at: Some("2026-01-01T12:05:00+00:00".to_string()),
            recurring: request.recurring,
            created_at: *self.now_ms.lock().unwrap(),
            stale: false,
        };
        self.jobs.lock().unwrap().push(job.clone());
        Ok(job)
    }

    fn list(&self) -> Result<Vec<CronJobView>, String> {
        if let Some(err) = self.list_error.lock().unwrap().clone() {
            return Err(err);
        }
        Ok(self.jobs.lock().unwrap().clone())
    }

    fn delete(&self, job_id: &str) -> Result<bool, String> {
        self.deleted.lock().unwrap().push(job_id.to_string());
        let mut jobs = self.jobs.lock().unwrap();
        let before = jobs.len();
        jobs.retain(|j| j.id != job_id);
        Ok(jobs.len() != before)
    }

    fn now_ms(&self) -> i64 {
        *self.now_ms.lock().unwrap()
    }
}

pub fn sample_automation(id: &str, name: &str) -> AutomationView {
    AutomationView {
        id: id.to_string(),
        name: name.to_string(),
        status: "active".to_string(),
        trigger: "cron 0 9 * * *".to_string(),
        action: "prompt: morning check".to_string(),
        next_due_at: Some("2026-01-02T09:00:00+00:00".to_string()),
        run_count: 0,
        last_outcome: None,
        last_output: None,
        author_session_id: Some("sess-1".to_string()),
    }
}

#[derive(Default)]
pub struct FakeAutomationPort {
    pub automations: Mutex<Vec<AutomationView>>,
    pub created: Mutex<Vec<AutomationCreateView>>,
    pub paused: Mutex<Vec<String>>,
    pub resumed: Mutex<Vec<String>>,
    pub deleted: Mutex<Vec<String>>,
    pub create_error: Mutex<Option<String>>,
    pub create_return: Mutex<Option<AutomationView>>,
}

impl FakeAutomationPort {
    pub fn new(items: Vec<AutomationView>) -> Arc<Self> {
        Arc::new(Self {
            automations: Mutex::new(items),
            ..Self::default()
        })
    }

    pub fn set_create_return(&self, view: Option<AutomationView>) {
        *self.create_return.lock().unwrap() = view;
    }
}

impl AutomationPort for FakeAutomationPort {
    fn create(&self, request: AutomationCreateView) -> Result<AutomationView, String> {
        if let Some(err) = self.create_error.lock().unwrap().clone() {
            return Err(err);
        }
        self.created.lock().unwrap().push(request.clone());
        if let Some(view) = self.create_return.lock().unwrap().clone() {
            return Ok(view);
        }
        let mut items = self.automations.lock().unwrap();
        let view = sample_automation(&format!("aut_{:08x}", items.len() + 1), &request.name);
        items.push(view.clone());
        Ok(view)
    }

    fn list(&self) -> Result<Vec<AutomationView>, String> {
        Ok(self.automations.lock().unwrap().clone())
    }

    fn pause(&self, automation_id: &str) -> Result<AutomationView, String> {
        self.paused.lock().unwrap().push(automation_id.to_string());
        let mut items = self.automations.lock().unwrap();
        let Some(view) = items.iter_mut().find(|a| a.id == automation_id) else {
            return Err(format!("No automation with id {automation_id}."));
        };
        view.status = "paused".to_string();
        Ok(view.clone())
    }

    fn resume(&self, automation_id: &str) -> Result<AutomationView, String> {
        self.resumed.lock().unwrap().push(automation_id.to_string());
        let mut items = self.automations.lock().unwrap();
        let Some(view) = items.iter_mut().find(|a| a.id == automation_id) else {
            return Err(format!("No automation with id {automation_id}."));
        };
        view.status = "active".to_string();
        Ok(view.clone())
    }

    fn delete(&self, automation_id: &str) -> Result<bool, String> {
        self.deleted.lock().unwrap().push(automation_id.to_string());
        let mut items = self.automations.lock().unwrap();
        let before = items.len();
        items.retain(|a| a.id != automation_id);
        Ok(items.len() != before)
    }
}
