//! Subagent runner control tests (spec 0019b): approval inheritance,
//! background delivery, resume/model binding, timeout and cancellation.

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use common::*;
use omnicode_agent::{CancelToken, action_fingerprint};
use omnicode_subagent::{ChildCredential, CredentialPool, ModelBinding, ModelPool, SubagentRunner};
use omnicode_tools::SubagentRequest;
use serde_json::json;

#[test]
fn approval_inheritance_and_new_risky_approval() {
    let h = harness();
    let approved_cmd = json!({"command": "echo inherited"});
    let fingerprint = action_fingerprint("Bash", &approved_cmd);
    let mut approved = BTreeSet::new();
    approved.insert(fingerprint);
    let model = ScriptedModel::new(vec![
        tool_call("c1", "Bash", approved_cmd),
        tool_call("c2", "Bash", json!({"command": "echo fresh"})),
        text("finished"),
    ]);
    let mut s = settings(&h, model.clone());
    s = s.with_session_approved(approved);
    let runner = SubagentRunner::new(s);
    let outcome = block_on(runner.spawn(SubagentRequest {
        prompt: "run commands".into(),
        description: "approval inheritance check".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(outcome.status, "completed");
    let approvals = model.approvals();
    assert_eq!(approvals.len(), 1, "inherited approval must not re-ask");
    assert_eq!(approvals[0].tool_name, "Bash");
    assert!(
        approvals[0]
            .args
            .get("command")
            .and_then(|v| v.as_str())
            .unwrap()
            .contains("fresh")
    );
    let calls = model.calls();
    let second = serde_json::to_string(&calls[1].messages).unwrap();
    assert!(second.contains("inherited"), "{second}");
    let third = serde_json::to_string(&calls[2].messages).unwrap();
    assert!(third.contains("was not approved"), "{third}");
}

#[test]
fn background_result_delivery_and_events() {
    let h = harness();
    let model = ScriptedModel::delayed(vec![text("background answer")], 40);
    let (tx, rx) = std::sync::mpsc::channel::<String>();
    let mut s = settings(&h, model.clone());
    s = s.with_background_delivery(Arc::new(move |text| {
        let _ = tx.send(text);
    }));
    let runner = SubagentRunner::new(s);
    let outcome = block_on(runner.spawn(SubagentRequest {
        prompt: "do it in background".into(),
        description: "background delivery check".into(),
        subagent_type: None,
        resume: None,
        run_in_background: true,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(outcome.status, "background");
    assert_eq!(outcome.agent_id, "agent-1");
    let delivered = rx
        .recv_timeout(Duration::from_secs(5))
        .expect("background delivery");
    assert_eq!(delivered, "[agent-1] background answer");
    let kinds = event_kinds(&h.store, &h.session_id, "main");
    assert!(kinds.contains(&"agent_spawned".to_string()));
    assert!(kinds.contains(&"agent_completed".to_string()));
    let child_kinds = event_kinds(&h.store, &h.session_id, "agent-1");
    assert!(child_kinds.contains(&"assistant_message".to_string()));
}

#[test]
fn resume_continues_context_and_keeps_model_binding() {
    let h = harness();
    let mut s = settings(&h, ScriptedModel::new(vec![text("first answer")]));
    let pool: ModelPool = serde_json::from_value::<omnicode_config::SecondaryModelSection>(json!({
        "models": {"fast": {"provider": "fast-provider", "model": "fast-model", "effort": "low"}}
    }))
    .map(|section| ModelPool::from_config(&section))
    .unwrap();
    s = s.with_model_pool(pool);
    let runner = SubagentRunner::new(s.clone());
    let first = block_on(runner.spawn(SubagentRequest {
        prompt: "first task".into(),
        description: "resume first task".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: Some("fast".into()),
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(first.provider, "fast-provider");
    assert_eq!(first.model, "fast-model");

    let resume_model = ScriptedModel::new(vec![text("second answer")]);
    let resume_runner = SubagentRunner::new(settings(&h, resume_model.clone()));
    let second = block_on(resume_runner.spawn(SubagentRequest {
        prompt: "second task".into(),
        description: "resume second task".into(),
        subagent_type: None,
        resume: Some("agent-1".into()),
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert!(second.resumed);
    assert_eq!(second.agent_id, "agent-1");
    assert_eq!(
        second.provider, "fast-provider",
        "resumed keeps its own model"
    );
    assert_eq!(second.model, "fast-model");
    let calls = resume_model.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].model, "fast-model");
    let prompt_history = serde_json::to_string(&calls[0].messages).unwrap();
    assert!(prompt_history.contains("first task"));
    assert!(prompt_history.contains("first answer"));
    assert!(prompt_history.contains("second task"));
    let child_kinds = event_kinds(&h.store, &h.session_id, "agent-1");
    assert_eq!(
        child_kinds
            .iter()
            .filter(|k| *k == "prompt_submitted")
            .count(),
        2
    );
    assert_eq!(
        child_kinds
            .iter()
            .filter(|k| *k == "assistant_message")
            .count(),
        2
    );
}

#[test]
fn timeout_cancels_child_and_emits_failed_event() {
    let h = harness();
    let model = ScriptedModel::pending();
    let observed = model.cancel_observed.clone();
    let s = settings(&h, model).with_timeout_ms(Some(40));
    let runner = SubagentRunner::new(s);
    let err = block_on(runner.spawn(SubagentRequest {
        prompt: "hang".into(),
        description: "timeout child task".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap_err();
    assert!(err.contains("timeout"), "{err}");
    for _ in 0..100 {
        if observed.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(observed.load(Ordering::SeqCst), "child cancellation fired");
    let records = h
        .store
        .lock()
        .unwrap()
        .records(&h.session_id, "main")
        .unwrap();
    let failed = records
        .iter()
        .find(|r| r.kind == "agent_failed")
        .expect("agent_failed event");
    assert!(
        failed
            .payload
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .contains("timeout")
    );
}

#[test]
fn parent_cancel_propagates_to_child() {
    let h = harness();
    let model = ScriptedModel::pending();
    let observed = model.cancel_observed.clone();
    let parent_cancel = CancelToken::new();
    let s = settings(&h, model).with_parent_cancel(parent_cancel.clone());
    let runner = SubagentRunner::new(s);
    let cancel_thread = parent_cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(30));
        cancel_thread.cancel();
    });
    let err = block_on(runner.spawn(SubagentRequest {
        prompt: "wait".into(),
        description: "parent cancel child".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap_err();
    assert!(err.contains("cancelled"), "{err}");
    for _ in 0..100 {
        if observed.load(Ordering::SeqCst) {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(observed.load(Ordering::SeqCst), "child observed cancel");
    let kinds = event_kinds(&h.store, &h.session_id, "main");
    assert!(kinds.contains(&"agent_failed".to_string()));
}

#[test]
fn background_message_uses_synthetic_prefix() {
    assert_eq!(
        omnicode_subagent::events::synthetic_result_message("agent-3", "done"),
        "[agent-3] done"
    );
}

#[test]
fn auto_resume_retries_failed_foreground_child() {
    let h = harness();
    let model = ScriptedModel::new(vec![Err("boom".into()), text("recovered")]);
    let mut s = settings(&h, model);
    s.auto_resume = true;
    let runner = SubagentRunner::new(s);
    let outcome = block_on(runner.spawn(SubagentRequest {
        prompt: "fail then recover".into(),
        description: "auto resume check".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(outcome.result, "recovered");
    assert!(outcome.resumed, "recovered run is a resume");
    let records = h
        .store
        .lock()
        .unwrap()
        .records(&h.session_id, "main")
        .unwrap();
    assert_eq!(
        records.iter().filter(|r| r.kind == "agent_failed").count(),
        1
    );
    assert_eq!(
        records.iter().filter(|r| r.kind == "agent_spawned").count(),
        2
    );
    assert_eq!(
        records
            .iter()
            .filter(|r| r.kind == "agent_completed")
            .count(),
        1
    );
    let child_kinds = event_kinds(&h.store, &h.session_id, "agent-1");
    assert_eq!(
        child_kinds
            .iter()
            .filter(|k| *k == "prompt_submitted")
            .count(),
        2
    );
}

struct RecordingPool {
    leases: std::sync::Mutex<Vec<(String, ModelBinding)>>,
    fail: bool,
}

impl CredentialPool for RecordingPool {
    fn lease(
        &self,
        agent_id: &str,
        binding: &ModelBinding,
    ) -> Result<Option<ChildCredential>, String> {
        self.leases
            .lock()
            .unwrap()
            .push((agent_id.to_string(), binding.clone()));
        if self.fail {
            return Err("credential pool exhausted".into());
        }
        Ok(Some(ChildCredential {
            provider: Some("pool-provider".into()),
            base_url: None,
            api_key: Some("pool-key".into()),
        }))
    }
}

#[test]
fn credential_pool_seam_leases_per_child_and_aborts_on_error() {
    let h = harness();
    let pool = Arc::new(RecordingPool {
        leases: std::sync::Mutex::new(Vec::new()),
        fail: false,
    });
    let model = ScriptedModel::new(vec![text("leased")]);
    let mut s = settings(&h, model);
    s.credential_pool = Some(pool.clone());
    let runner = SubagentRunner::new(s.clone());
    let outcome = block_on(runner.spawn(SubagentRequest {
        prompt: "use credential".into(),
        description: "credential lease task".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap();
    assert_eq!(outcome.result, "leased");
    let leases = pool.leases.lock().unwrap();
    assert_eq!(leases.len(), 1);
    assert_eq!(leases[0].0, "agent-1");
    assert_eq!(leases[0].1.provider, "primary-provider");
    drop(leases);

    let failing = Arc::new(RecordingPool {
        leases: std::sync::Mutex::new(Vec::new()),
        fail: true,
    });
    let mut s2 = settings(&h, ScriptedModel::new(vec![text("never")]));
    s2.credential_pool = Some(failing);
    let runner2 = SubagentRunner::new(s2);
    let err = block_on(runner2.spawn(SubagentRequest {
        prompt: "no credential".into(),
        description: "credential failure task".into(),
        subagent_type: None,
        resume: None,
        run_in_background: false,
        model: None,
        images: Vec::new(),
        ..Default::default()
    }))
    .unwrap_err();
    assert!(err.contains("credential pool exhausted"), "{err}");
}
