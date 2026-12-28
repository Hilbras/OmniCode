//! Crash recovery tests (spec 0050b): claim recovery, bounded attempts,
//! orphan reconciliation at drain start, instruction-delta delivery ordering.

mod execution_support;

use execution_support::{mock_provider, sdk_config, text_sse};
use omnicode_sdk::recovery::{RecoveryStatus, continuation_instruction};
use omnicode_sdk::{Harness, harness::HarnessOptions};
use serde_json::json;

fn simulate_crash(home: &std::path::Path, work: &std::path::Path, title: &str) -> String {
    let harness = Harness::with_options(HarnessOptions::new(home).with_cwd(work)).unwrap();
    let handle = harness.create_session(title).unwrap();
    handle
        .append_event("execution_claimed", json!({"claim_id": "crash-1"}))
        .unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "do the work"}))
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({
                "id": "m-1-1",
                "text": "",
                "tool_calls": [{"id": "c1", "name": "Read", "args": {}}],
            }),
        )
        .unwrap();
    handle
        .append_event(
            "tool_call",
            json!({
                "assistant_message_id": "m-1-1",
                "calls": [{"id": "c1", "name": "Read", "args": {}}],
            }),
        )
        .unwrap();
    handle.id()
}

#[test]
fn crash_recovery_records_continuation_reconciles_orphans_and_releases() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let sid = simulate_crash(&home, &work, "crash");

    // Reopen the store (simulated restart, clean in-memory coordinator).
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let reports = harness.recover_claimed().unwrap();
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(report.session_id, sid);
    assert_eq!(report.status, RecoveryStatus::ContinuationRecorded);
    assert_eq!(report.attempt, 1);
    assert_eq!(report.orphans, 1);
    assert!(report.claim_id.as_deref().is_some_and(|id| id != "crash-1"));
    let instruction = report
        .instruction_event
        .as_ref()
        .expect("instruction delta");
    assert_eq!(instruction.kind, "instructions_updated");
    let continuation = report.continuation_event.as_ref().expect("continuation");
    assert_eq!(continuation.kind, "prompt_submitted");
    assert_eq!(continuation.payload["synthetic"], true);
    assert_eq!(continuation.payload["source"], "recovery");
    assert_eq!(
        continuation.payload["text"].as_str().unwrap(),
        continuation_instruction(1)
    );

    let handle = harness.get_session(&sid).unwrap();
    let events = handle.events().unwrap();
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    // Recovery claim supersedes crash claim with attempt 1.
    let recovery_claim = events
        .iter()
        .filter(|e| e.kind == "execution_claimed")
        .nth(1)
        .expect("recovery claim");
    assert_eq!(recovery_claim.payload["attempt"], 1);
    assert_eq!(recovery_claim.payload["recovery_of"], "crash-1");
    let release = events
        .iter()
        .rev()
        .find(|e| e.kind == "execution_released")
        .expect("release");
    assert_eq!(release.payload["outcome"], "recovered");
    // Orphan reconciled at drain start, preserving assistant attribution.
    let orphan = events
        .iter()
        .find(|e| e.kind == "tool_result" && e.payload["orphan"] == true)
        .expect("orphan result");
    assert_eq!(orphan.payload["call_id"], "c1");
    assert_eq!(orphan.payload["assistant_message_id"], "m-1-1");
    assert_eq!(orphan.payload["is_error"], true);
    // Wire order: recovery claim -> orphan -> instruction delta -> continuation -> marker -> release.
    let continuation_seq = continuation.seq;
    let marker = events
        .iter()
        .find(|e| {
            e.kind == "inbox_delivered"
                && e.payload["item_id"] == continuation.payload["inbox_item_id"]
        })
        .expect("delivery marker");
    assert!(recovery_claim.seq < orphan.seq);
    assert!(orphan.seq < instruction.seq);
    assert!(instruction.seq < continuation_seq);
    assert!(continuation_seq < marker.seq);
    assert!(marker.seq < release.seq);
    let _ = kinds;
    assert!(handle.active_claim().unwrap().is_none());
    assert!(handle.inbox_pending().unwrap().is_empty());
    // A second recovery finds nothing.
    assert!(harness.recover_claimed().unwrap().is_empty());
}

#[test]
fn recovery_resumes_turn_when_provider_is_configured() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (base, requests) = rt.block_on(mock_provider(vec![text_sse("recovered ok")], 0));
    sdk_config(&home, &base, "OMNICODE_SDK_RECOVER_KEY");
    unsafe { std::env::set_var("OMNICODE_SDK_RECOVER_KEY", "sk-local") };
    let sid = simulate_crash(&home, &work, "crash-provider");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let reports = harness.recover_claimed().unwrap();
    assert_eq!(reports.len(), 1);
    let report = &reports[0];
    assert_eq!(report.session_id, sid);
    assert_eq!(report.status, RecoveryStatus::Resumed);
    assert_eq!(report.attempt, 1);
    assert_eq!(report.orphans, 1);
    let turn = report.turn.as_ref().expect("recovery turn");
    assert!(
        turn.events
            .iter()
            .any(|e| e.kind == "assistant_message" && e.payload["text"] == "recovered ok"),
        "{:?}",
        turn.events
    );
    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    let body = String::from_utf8_lossy(&reqs[0]);
    assert!(
        body.contains("recovery attempt 1"),
        "provider request missing continuation: {body}"
    );
    drop(reqs);
    let handle = harness.get_session(&sid).unwrap();
    let events = handle.events().unwrap();
    let release = events
        .iter()
        .rev()
        .find(|e| e.kind == "execution_released")
        .expect("release");
    assert_eq!(release.payload["outcome"], "success");
    assert!(handle.active_claim().unwrap().is_none());
    let prompt = events
        .iter()
        .find(|e| e.kind == "prompt_submitted" && e.payload["source"] == "recovery")
        .expect("continuation prompt");
    let instruction = events
        .iter()
        .find(|e| e.kind == "instructions_updated")
        .expect("instruction delta");
    assert!(instruction.seq < prompt.seq);
    drop(rt);
}

#[test]
fn recovery_attempts_are_bounded_and_exhausted_claims_release() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("exhausted").unwrap();
    let sid = handle.id();
    handle
        .append_event(
            "execution_claimed",
            json!({"claim_id": "old-claim", "attempt": 3}),
        )
        .unwrap();
    drop(handle);
    drop(harness);

    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let reports = harness.recover_claimed().unwrap();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].status, RecoveryStatus::Exhausted);
    assert_eq!(reports[0].attempt, 3);
    assert_eq!(reports[0].claim_id.as_deref(), Some("old-claim"));
    assert!(reports[0].continuation_event.is_none());
    let handle = harness.get_session(&sid).unwrap();
    let events = handle.events().unwrap();
    let release = events
        .iter()
        .rev()
        .find(|e| e.kind == "execution_released")
        .unwrap();
    assert_eq!(release.payload["outcome"], "recovery_exhausted");
    assert!(handle.active_claim().unwrap().is_none());
    assert!(harness.recover_claimed().unwrap().is_empty());
}
