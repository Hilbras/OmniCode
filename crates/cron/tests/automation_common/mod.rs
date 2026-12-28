//! Shared fake host/service helpers for automation tests.

#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use super::common::Harness;
use omnicode_cron::{
    AutomationAction, AutomationConfig, AutomationCreateRequest, AutomationEvent, AutomationHost,
    AutomationPromptRequest, AutomationPromptResult, AutomationService, AutomationTrigger,
};

#[derive(Default)]
pub struct FakeHost {
    requests: Mutex<Vec<AutomationPromptRequest>>,
    failures_left: Mutex<u32>,
    output: Mutex<String>,
}

impl FakeHost {
    pub fn failing(times: u32) -> Self {
        Self {
            failures_left: Mutex::new(times),
            ..Self::default()
        }
    }

    pub fn set_output(&self, output: &str) {
        *self.output.lock().unwrap() = output.to_string();
    }

    pub fn requests(&self) -> Vec<AutomationPromptRequest> {
        self.requests.lock().unwrap().clone()
    }
}

impl AutomationHost for FakeHost {
    fn prompt(&self, request: &AutomationPromptRequest) -> Result<AutomationPromptResult, String> {
        self.requests.lock().unwrap().push(request.clone());
        let mut failures = self.failures_left.lock().unwrap();
        if *failures > 0 {
            *failures -= 1;
            return Err("mock prompt failure".into());
        }
        let session = request
            .run_session_id
            .clone()
            .or_else(|| request.session_id.clone())
            .unwrap_or_else(|| "mock-session".into());
        Ok(AutomationPromptResult {
            session_id: session,
            output: self.output.lock().unwrap().clone(),
        })
    }
}

pub fn request(
    name: &str,
    trigger: AutomationTrigger,
    action: AutomationAction,
) -> AutomationCreateRequest {
    AutomationCreateRequest {
        name: name.to_string(),
        trigger,
        action,
        directory: None,
        timezone: None,
        expires: None,
        timeout: None,
        state: None,
        author_session_id: Some("sess-owner".into()),
        author_agent: Some("main".into()),
    }
}

pub fn prompt_action(prompt: &str) -> AutomationAction {
    AutomationAction::Prompt {
        prompt: prompt.to_string(),
        to: None,
    }
}

pub fn service(
    h: &Harness,
    owner: &str,
    host: Arc<FakeHost>,
) -> (AutomationService, Arc<Mutex<Vec<AutomationEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink_events = events.clone();
    let svc = AutomationService::new(
        &h.home,
        AutomationConfig::default(),
        h.clock.clone(),
        owner,
        host,
    )
    .with_event_sink(Arc::new(move |event| {
        sink_events.lock().unwrap().push(event);
    }));
    (svc, events)
}

pub fn at_trigger(at: &str) -> AutomationTrigger {
    AutomationTrigger::At {
        at: at.to_string(),
        tz: None,
    }
}
