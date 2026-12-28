//! Automation run tests: prompt/shell/event actions, retries, leader lease,
//! parallel cap and expiry.
mod automation_common;
mod common;

use std::sync::Arc;

use automation_common::*;
use common::{Harness, utc};
use omnicode_cron::limits::AUTOMATION_RETRY_DELAY_MS;
use omnicode_cron::{
    AutomationAction, AutomationConfig, AutomationOutcome, AutomationService, AutomationStatus,
    AutomationTrigger, LeaderLease, PromptTarget, run_session_id,
};
use serde_json::json;

#[test]
fn prompt_action_fires_and_retries_adopt_same_run_session() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let host = Arc::new(FakeHost::failing(2));
    host.set_output("done");
    let (svc, events) = service(&h, "host-a", host.clone());
    let automation = svc
        .create(request(
            "subagent check",
            at_trigger("in 1 minute"),
            AutomationAction::Prompt {
                prompt: "do work".into(),
                to: Some(PromptTarget {
                    session: None,
                    subagent: Some("coder".into()),
                    model: Some("openai/gpt-5".into()),
                }),
            },
        ))
        .unwrap();
    let due = base + 60_000;
    h.at(due);
    let first = svc.tick().unwrap();
    assert_eq!(first.runs.len(), 1);
    assert_eq!(first.runs[0].outcome, AutomationOutcome::Failed);
    let stored = svc.get(&automation.id).unwrap().unwrap();
    assert_eq!(stored.run_count, 0);
    assert_eq!(stored.attempts, 1);
    assert_eq!(stored.retry_at, Some(due + AUTOMATION_RETRY_DELAY_MS));
    // Before retry delay: not due again.
    h.at(due + 1_000);
    assert!(svc.tick().unwrap().runs.is_empty());

    h.at(due + AUTOMATION_RETRY_DELAY_MS);
    let second = svc.tick().unwrap();
    assert_eq!(second.runs[0].outcome, AutomationOutcome::Failed);
    // Third attempt succeeds; all three share run 1 and the same run session.
    h.at(due + 2 * AUTOMATION_RETRY_DELAY_MS);
    let third = svc.tick().unwrap();
    assert_eq!(third.runs.len(), 1);
    assert_eq!(third.runs[0].outcome, AutomationOutcome::Fired);
    assert_eq!(third.runs[0].run, 1);
    assert_eq!(third.runs[0].output.as_deref(), Some("done"));
    let requests = host.requests();
    assert_eq!(requests.len(), 3);
    let expected = run_session_id(&automation.id, 1);
    for req in &requests {
        assert_eq!(req.run, 1);
        assert_eq!(req.run_session_id.as_deref(), Some(expected.as_str()));
        assert_eq!(req.subagent.as_deref(), Some("coder"));
        assert_eq!(req.model.as_deref(), Some("openai/gpt-5"));
        assert_eq!(req.prompt, "do work");
    }
    assert_eq!(third.runs[0].session_id.as_deref(), Some(expected.as_str()));
    let stored = svc.get(&automation.id).unwrap().unwrap();
    assert_eq!(stored.run_count, 1);
    assert_eq!(stored.status, AutomationStatus::Done);
    assert_eq!(stored.last_outcome, Some(AutomationOutcome::Fired));
    assert_eq!(stored.last_output.as_deref(), Some("done"));
    let outcomes: Vec<String> = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e.kind == "automation_outcome")
        .map(|e| e.payload["outcome"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(outcomes, vec!["failed", "failed", "fired"]);
    // Completed `at` automation does not run again.
    assert!(svc.tick().unwrap().runs.is_empty());
}

#[test]
fn shell_action_runs_in_directory_and_failures_retry() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let dir = tempfile::tempdir().unwrap();
    let mut req = request(
        "say hi",
        at_trigger("in 1 minute"),
        AutomationAction::Shell {
            command: "printf hello".into(),
        },
    );
    req.directory = Some(dir.path().display().to_string());
    let host = Arc::new(FakeHost::default());
    let (svc, _) = service(&h, "host-a", host);
    let automation = svc.create(req).unwrap();
    h.at(base + 60_000);
    let report = svc.tick().unwrap();
    assert_eq!(report.runs.len(), 1);
    assert_eq!(report.runs[0].outcome, AutomationOutcome::Fired);
    assert_eq!(report.runs[0].output.as_deref(), Some("hello"));
    assert_eq!(
        svc.get(&automation.id).unwrap().unwrap().status,
        AutomationStatus::Done
    );

    // Non-zero shell exits fail and schedule a retry.
    let fail = request(
        "failing shell",
        at_trigger("in 1 minute"),
        AutomationAction::Shell {
            command: "printf nope; exit 3".into(),
        },
    );
    let failing = svc.create(fail).unwrap();
    h.at(base + 120_000);
    let report = svc.tick().unwrap();
    let record = report
        .runs
        .iter()
        .find(|r| r.automation_id == failing.id)
        .unwrap();
    assert_eq!(record.outcome, AutomationOutcome::Failed);
    let stored = svc.get(&failing.id).unwrap().unwrap();
    assert_eq!(stored.attempts, 1);
    assert!(stored.retry_at.is_some());
}

#[test]
fn event_trigger_matches_args_and_injects_untrusted_payload() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let host = Arc::new(FakeHost::default());
    host.set_output("ok");
    let (svc, events) = service(&h, "host-a", host.clone());
    let automation = svc
        .create(request(
            "watch build",
            AutomationTrigger::Event {
                server: "ci".into(),
                event: "build.changed".into(),
                args: Some(json!({"build": 7})),
            },
            prompt_action("review the build"),
        ))
        .unwrap();
    assert_eq!(automation.next_due_at, None);
    assert!(svc.tick().unwrap().runs.is_empty());
    // Non-matching args do nothing.
    assert!(
        svc.trigger_event("ci", "build.changed", Some(json!({"build": 8})))
            .unwrap()
            .runs
            .is_empty()
    );
    assert!(host.requests().is_empty());
    let report = svc
        .trigger_event(
            "ci",
            "build.changed",
            Some(json!({"build": 7, "status": "success"})),
        )
        .unwrap();
    assert_eq!(report.runs.len(), 1);
    assert_eq!(report.runs[0].outcome, AutomationOutcome::Fired);
    assert_eq!(report.runs[0].run, 1);
    let req = &host.requests()[0];
    assert!(
        req.prompt
            .starts_with("review the build\n\nExternal ci/build.changed event")
    );
    assert!(req.prompt.contains("\"status\":\"success\""));
    assert_eq!(req.event.as_ref().unwrap()["server"].as_str(), Some("ci"));
    let stored = svc.get(&automation.id).unwrap().unwrap();
    assert_eq!(stored.run_count, 1);
    assert_eq!(stored.status, AutomationStatus::Active);
    // Second event is run 2.
    let report = svc
        .trigger_event("ci", "build.changed", Some(json!({"build": 7})))
        .unwrap();
    assert_eq!(report.runs[0].run, 2);
    let outcome = events
        .lock()
        .unwrap()
        .iter()
        .rfind(|e| e.kind == "automation_outcome")
        .cloned()
        .unwrap();
    assert_eq!(outcome.payload["automation_id"], automation.id);
    assert_eq!(outcome.payload["outcome"], "fired");
}

#[test]
fn leader_lease_blocks_second_host_and_parallel_cap_limits_tick() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let host_a = Arc::new(FakeHost::default());
    let host_b = Arc::new(FakeHost::default());
    let (a, _) = service(&h, "host-a", host_a.clone());
    let (b, _) = service(&h, "host-b", host_b.clone());
    let cfg = AutomationConfig {
        max_parallel_jobs: 2,
        ..AutomationConfig::default()
    };
    let capped_a = AutomationService::new(
        &h.home,
        cfg.clone(),
        h.clock.clone(),
        "host-a",
        host_a.clone(),
    );
    let capped_b = AutomationService::new(&h.home, cfg, h.clock.clone(), "host-b", host_b.clone());
    for i in 0..3 {
        capped_a
            .create(request(
                &format!("job {i}"),
                at_trigger("in 1 minute"),
                prompt_action(&format!("run {i}")),
            ))
            .unwrap();
    }
    let due = base + 60_000;
    h.at(due);
    // Host A takes the leader lease and runs at most max_parallel_jobs=2.
    let report = capped_a.tick().unwrap();
    assert_eq!(report.runs.len(), 2);
    assert!(!report.leader_held);
    // Host B cannot run while A's lease is live.
    let report = capped_b.tick().unwrap();
    assert!(report.leader_held);
    assert!(report.runs.is_empty());
    assert_eq!(host_b.requests().len(), 0);
    // Next tick by A runs the remaining job.
    let report = capped_a.tick().unwrap();
    assert_eq!(report.runs.len(), 1);
    // After the lease expires, host B can take over.
    let later = due + 61_000;
    h.at(later);
    let report = capped_b.tick().unwrap();
    assert!(!report.leader_held);
    assert_eq!(LeaderLease::read(&h.home).unwrap().unwrap().owner, "host-b");
    // Host A's separate service cannot tick now.
    let report = a.tick().unwrap();
    assert!(report.leader_held);
    let _ = b;
}

#[test]
fn expires_marks_done_and_reports_expired() {
    let base = utc(2026, 1, 1, 12, 0, 0);
    let h = Harness::new(base);
    let host = Arc::new(FakeHost::default());
    let (svc, events) = service(&h, "host-a", host.clone());
    let mut req = request(
        "repeating",
        AutomationTrigger::Every {
            every: "1 minute".into(),
            tz: None,
        },
        prompt_action("tick"),
    );
    req.expires = Some("in 2 minutes".into());
    let automation = svc.create(req).unwrap();
    assert_eq!(automation.next_due_at, Some(base + 60_000));
    h.at(base + 60_000);
    assert_eq!(svc.tick().unwrap().runs.len(), 1);
    h.at(base + 120_000);
    let report = svc.tick().unwrap();
    assert!(report.runs.is_empty());
    assert_eq!(report.expired, vec![automation.id.clone()]);
    let stored = svc.get(&automation.id).unwrap().unwrap();
    assert_eq!(stored.status, AutomationStatus::Done);
    assert_eq!(stored.last_outcome, Some(AutomationOutcome::Expired));
    let outcome = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| e.kind == "automation_outcome" && e.payload["outcome"] == "expired")
        .count();
    assert_eq!(outcome, 1);
}
