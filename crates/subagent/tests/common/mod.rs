//! Shared fixtures for subagent runner tests.
#![allow(dead_code)]

use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use omnicode_agent::{ApprovalOutcome, ApprovalPrompt};
use omnicode_providers::{ModelRequest, StopReason, StreamEvent};
use omnicode_session::SessionStore;
use omnicode_subagent::{
    AgentDiscovery, ChildModel, ChildModelContext, DiscoveryOptions, ModelBinding,
    SubagentSettings, discover,
};
use omnicode_tools::builtins;

pub struct ScriptedModel {
    responses: Mutex<VecDeque<Result<Vec<StreamEvent>, String>>>,
    calls: Mutex<Vec<ModelRequest>>,
    approvals: Mutex<Vec<ApprovalPrompt>>,
    approval: ApprovalOutcome,
    delay_ms: u64,
    pending_until_cancel: AtomicBool,
    pub cancel_observed: Arc<AtomicBool>,
}

impl ScriptedModel {
    pub fn new(responses: Vec<Result<Vec<StreamEvent>, String>>) -> Arc<Self> {
        Arc::new(Self {
            responses: Mutex::new(responses.into_iter().collect()),
            calls: Mutex::new(Vec::new()),
            approvals: Mutex::new(Vec::new()),
            approval: ApprovalOutcome::Deny,
            delay_ms: 0,
            pending_until_cancel: AtomicBool::new(false),
            cancel_observed: Arc::new(AtomicBool::new(false)),
        })
    }

    pub fn pending() -> Arc<Self> {
        let model = Self::new(Vec::new());
        // Cannot mutate Arc; build via helper.
        Arc::new(Self {
            responses: Mutex::new(VecDeque::new()),
            calls: Mutex::new(Vec::new()),
            approvals: Mutex::new(Vec::new()),
            approval: ApprovalOutcome::Deny,
            delay_ms: 0,
            pending_until_cancel: AtomicBool::new(true),
            cancel_observed: model.cancel_observed.clone(),
        })
    }

    pub fn delayed(responses: Vec<Result<Vec<StreamEvent>, String>>, delay_ms: u64) -> Arc<Self> {
        let model = Self::new(responses);
        Arc::new(Self {
            responses: Mutex::new(model.responses.lock().unwrap().drain(..).collect()),
            calls: Mutex::new(Vec::new()),
            approvals: Mutex::new(Vec::new()),
            approval: ApprovalOutcome::Deny,
            delay_ms,
            pending_until_cancel: AtomicBool::new(false),
            cancel_observed: model.cancel_observed.clone(),
        })
    }

    pub fn calls(&self) -> Vec<ModelRequest> {
        self.calls.lock().unwrap().clone()
    }

    pub fn approvals(&self) -> Vec<ApprovalPrompt> {
        self.approvals.lock().unwrap().clone()
    }
}

impl ChildModel for ScriptedModel {
    fn call(
        &self,
        ctx: &ChildModelContext,
        request: ModelRequest,
    ) -> Pin<Box<dyn Future<Output = Result<Vec<StreamEvent>, String>> + Send + '_>> {
        self.calls.lock().unwrap().push(request);
        if self.pending_until_cancel.load(Ordering::SeqCst) {
            let cancel = ctx.cancel.clone();
            let observed = self.cancel_observed.clone();
            std::thread::spawn(move || {
                for _ in 0..200 {
                    if cancel.is_cancelled() {
                        observed.store(true, Ordering::SeqCst);
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            return Box::pin(async {
                std::future::pending::<Result<Vec<StreamEvent>, String>>().await
            });
        }
        let response = {
            let mut queue = self.responses.lock().unwrap();
            queue
                .pop_front()
                .unwrap_or_else(|| Err("no scripted response".into()))
        };
        let delay = self.delay_ms;
        Box::pin(async move {
            if delay > 0 {
                tokio::time::sleep(Duration::from_millis(delay)).await;
            }
            response
        })
    }

    fn approve(
        &self,
        _ctx: &ChildModelContext,
        prompt: ApprovalPrompt,
    ) -> Pin<Box<dyn Future<Output = ApprovalOutcome> + Send + '_>> {
        self.approvals.lock().unwrap().push(prompt);
        let outcome = self.approval.clone();
        Box::pin(async move { outcome })
    }
}

pub fn text(text: &str) -> Result<Vec<StreamEvent>, String> {
    Ok(vec![
        StreamEvent::TextDelta {
            text: text.to_string(),
        },
        StreamEvent::Done {
            stop: StopReason::EndTurn,
        },
    ])
}

pub fn tool_call(
    id: &str,
    name: &str,
    args: serde_json::Value,
) -> Result<Vec<StreamEvent>, String> {
    Ok(vec![
        StreamEvent::ToolCall {
            id: id.to_string(),
            name: name.to_string(),
            args,
        },
        StreamEvent::Done {
            stop: StopReason::ToolUse,
        },
    ])
}

pub struct Harness {
    pub _dir: tempfile::TempDir,
    pub store: Arc<Mutex<SessionStore>>,
    pub session_id: String,
    pub cwd: std::path::PathBuf,
    pub profiles: Arc<AgentDiscovery>,
}

pub fn harness() -> Harness {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let cwd = dir.path().join("ws");
    std::fs::create_dir_all(&cwd).unwrap();
    let store = Arc::new(Mutex::new(SessionStore::open(&home).unwrap()));
    let meta = store
        .lock()
        .unwrap()
        .create_in("test", cwd.to_str().unwrap())
        .unwrap();
    let opts = DiscoveryOptions::new(&cwd, &home).with_user_home(home.join("nouser"));
    let profiles = Arc::new(discover(&opts).unwrap());
    Harness {
        _dir: dir,
        store,
        session_id: meta.id,
        cwd,
        profiles,
    }
}

pub fn settings(h: &Harness, model: Arc<dyn ChildModel>) -> SubagentSettings {
    SubagentSettings::new(
        &h.session_id,
        h.profiles.clone(),
        ModelBinding::new("primary-provider", "primary-model", Some("high".into())),
        model,
        h.store.clone(),
    )
    .with_cwd(&h.cwd)
    .with_base_prompt("BASE PROMPT")
    .with_registry(builtins::registry())
}

pub fn block_on<F: Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

pub fn event_kinds(store: &Arc<Mutex<SessionStore>>, session: &str, agent: &str) -> Vec<String> {
    store
        .lock()
        .unwrap()
        .records(session, agent)
        .unwrap()
        .into_iter()
        .map(|r| r.kind)
        .collect()
}
