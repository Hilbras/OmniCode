//! Execution coordinator + write-ahead claim tests (spec 0050b).

mod execution_support;

use std::sync::Arc;
use std::sync::mpsc::RecvTimeoutError;
use std::time::Duration;

use execution_support::{mock_provider, sdk_config, text_sse};
use omnicode_sdk::execution::{ExecutionCoordinator, WakeOutcome};
use omnicode_sdk::session::{InboxDraft, InboxStatus};
use omnicode_sdk::{Harness, harness::HarnessOptions};

#[test]
fn coordinator_coalesces_wakes_and_joins_active_session() {
    let coord = ExecutionCoordinator::new();
    assert_eq!(coord.wake("s1"), WakeOutcome::Woke);
    assert_eq!(coord.wake("s1"), WakeOutcome::Coalesced);
    assert_eq!(coord.wake("s1"), WakeOutcome::Coalesced);
    assert_eq!(coord.wake_count("s1"), 3);

    // The first begin consumes the pending wake as a follow-up flag.
    let lease = coord.begin("s1");
    assert!(lease.follow_up());
    assert!(coord.is_active("s1"));
    assert_eq!(coord.active(), vec!["s1".to_string()]);
    // Wakes during an active execution coalesce into one follow-up.
    assert_eq!(coord.wake("s1"), WakeOutcome::Coalesced);
    assert_eq!(coord.wake("s1"), WakeOutcome::Coalesced);
    assert!(coord.has_pending_wake("s1"));
    drop(lease);

    let follow_up = coord.begin("s1");
    assert!(follow_up.follow_up());
    drop(follow_up);
    let next = coord.begin("s1");
    assert!(!next.follow_up());
    drop(next);
    assert!(coord.active().is_empty());
}

#[test]
fn coordinator_runs_different_sessions_concurrently_and_joins_one() {
    let coord = Arc::new(ExecutionCoordinator::new());
    let a = coord.begin("a");
    let b = coord.begin("b");
    assert_eq!(coord.active(), vec!["a".to_string(), "b".to_string()]);
    drop(a);
    assert_eq!(coord.active(), vec!["b".to_string()]);
    drop(b);
    assert!(coord.active().is_empty());

    // A second begin for the same session waits (joins) the active lease.
    let lease = coord.begin("joined");
    let c2 = coord.clone();
    let (tx, rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let _lease = c2.begin("joined");
        tx.send(()).unwrap();
    });
    assert!(matches!(
        rx.recv_timeout(Duration::from_millis(50)),
        Err(RecvTimeoutError::Timeout)
    ));
    drop(lease);
    rx.recv_timeout(Duration::from_secs(2)).unwrap();
    worker.join().unwrap();
}

#[test]
fn claim_release_on_success_failure_and_interrupt() {
    // Success: a normal configured provider turn claims then releases success.
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (base, _reqs) = rt.block_on(mock_provider(vec![text_sse("ok")], 0));
    sdk_config(&home, &base, "OMNICODE_SDK_EXEC_KEY");
    unsafe { std::env::set_var("OMNICODE_SDK_EXEC_KEY", "sk-local") };
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("success").unwrap();
    handle.prompt("hi").unwrap();
    let events = handle.events().unwrap();
    let kinds: Vec<&str> = events.iter().map(|e| e.kind.as_str()).collect();
    let claimed = kinds
        .iter()
        .position(|k| *k == "execution_claimed")
        .unwrap();
    let released = kinds
        .iter()
        .position(|k| *k == "execution_released")
        .unwrap();
    assert!(claimed < released);
    let release = events
        .iter()
        .find(|e| e.kind == "execution_released")
        .unwrap();
    assert_eq!(release.payload["outcome"], "success");
    assert!(handle.active_claim().unwrap().is_none());

    // Failure: runtime config error after the claim releases failure.
    let fail_home = dir.path().join("fail-home");
    std::fs::create_dir_all(&fail_home).unwrap();
    std::fs::write(
        fail_home.join("config.toml"),
        "[model]\nprovider = \"local\"\nmodel = \"local/test-model\"\n",
    )
    .unwrap();
    let fail_harness =
        Harness::with_options(HarnessOptions::new(&fail_home).with_cwd(&work)).unwrap();
    let fail_handle = fail_harness.create_session("failure").unwrap();
    assert!(fail_handle.prompt("hi").is_err());
    let events = fail_handle.events().unwrap();
    let release = events
        .iter()
        .find(|e| e.kind == "execution_released")
        .unwrap();
    assert_eq!(release.payload["outcome"], "failure");
    assert!(fail_handle.active_claim().unwrap().is_none());
}

#[test]
fn interrupt_stops_local_execution_without_deleting_pending_input() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let (base, _reqs) = rt.block_on(mock_provider(vec![text_sse("late")], 600));
    sdk_config(&home, &base, "OMNICODE_SDK_INTERRUPT_KEY");
    unsafe { std::env::set_var("OMNICODE_SDK_INTERRUPT_KEY", "sk-local") };
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("interrupt").unwrap();
    handle
        .inbox_admit(InboxDraft::queue("pending-1", "still pending"))
        .unwrap();
    let worker_handle = handle.clone();
    let worker = std::thread::spawn(move || worker_handle.prompt("slow prompt"));
    let start = std::time::Instant::now();
    while !handle.is_executing() && start.elapsed() < Duration::from_secs(5) {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(handle.is_executing());
    assert!(handle.interrupt());
    let turn = worker.join().unwrap().unwrap();
    assert!(!handle.interrupt(), "nothing active after turn ended");
    let outcome = turn
        .events
        .iter()
        .rev()
        .find(|e| e.kind == "note" && e.payload.get("turn_outcome").is_some())
        .map(|e| e.payload["turn_outcome"].as_str().unwrap_or("").to_string())
        .unwrap_or_default();
    assert_eq!(outcome, "cancelled", "{:?}", turn.events);
    let events = handle.events().unwrap();
    let release = events
        .iter()
        .rev()
        .find(|e| e.kind == "execution_released")
        .unwrap();
    assert_eq!(release.payload["outcome"], "interrupted");
    // Pending inbox input survives interruption.
    let pending = handle.inbox_pending().unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].item_id, "pending-1");
    assert_eq!(pending[0].status, InboxStatus::Pending);
    assert!(handle.active_claim().unwrap().is_none());
}

#[test]
fn abandoned_claim_survives_coordinator_drop_and_store_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("crash").unwrap();
    let sid = handle.id();
    let guard = omnicode_sdk::execution::ClaimGuard::begin(&handle).unwrap();
    let claim_id = guard.claim_id().to_string();
    guard.abandon();
    assert_eq!(handle.active_claim().unwrap().unwrap().claim_id, claim_id);
    drop(handle);
    drop(harness);

    // Reopen store + fresh process-local coordinator: the claim is still active.
    let reopened = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = reopened.get_session(&sid).unwrap();
    let claim = handle.active_claim().unwrap().expect("claim preserved");
    assert_eq!(claim.claim_id, claim_id);
    assert_eq!(claim.attempt, 0);
}
