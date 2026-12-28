//! Session execution claims + durable log cursor tests (spec 0050b).

use omnicode_kernel::KernelError;
use omnicode_session::claims::{
    MAX_RECOVERY_ATTEMPTS, OUTCOME_FAILURE, OUTCOME_INTERRUPTED, OUTCOME_RECOVERY_EXHAUSTED,
    OUTCOME_SUCCESS, RecoveryClaimOutcome, active_claim_from_records,
};
use omnicode_session::log::is_live_only;
use omnicode_session::{MAIN_AGENT, SessionStore};

fn setup() -> (tempfile::TempDir, SessionStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    (dir, store)
}

#[test]
fn claim_release_matrix() {
    let (_dir, store) = setup();
    let sid = store.create("claims").unwrap().id;
    assert!(store.active_claim(&sid).unwrap().is_none());
    assert!(matches!(
        store.claim_recovery(&sid, "rec-0").unwrap(),
        RecoveryClaimOutcome::NoClaim
    ));

    for (claim_id, outcome) in [
        ("c-ok", OUTCOME_SUCCESS),
        ("c-fail", OUTCOME_FAILURE),
        ("c-int", OUTCOME_INTERRUPTED),
    ] {
        let claimed = store.claim_execution(&sid, claim_id).unwrap();
        assert_eq!(claimed.kind, "execution_claimed");
        let active = store.active_claim(&sid).unwrap().unwrap();
        assert_eq!(active.claim_id, claim_id);
        assert_eq!(active.attempt, 0);
        assert_eq!(active.seq, claimed.seq);
        // Wrong id cannot release the active claim.
        assert!(
            store
                .release_execution(&sid, "other-id", OUTCOME_SUCCESS)
                .unwrap()
                .is_none()
        );
        assert!(store.active_claim(&sid).unwrap().is_some());
        let released = store
            .release_execution(&sid, claim_id, outcome)
            .unwrap()
            .expect("release");
        assert_eq!(released.kind, "execution_released");
        assert_eq!(released.payload["claim_id"], claim_id);
        assert_eq!(released.payload["outcome"], outcome);
        assert!(store.active_claim(&sid).unwrap().is_none());
        assert!(
            store
                .release_execution(&sid, claim_id, outcome)
                .unwrap()
                .is_none()
        );
    }

    // Invalid ids are rejected.
    assert!(matches!(
        store.claim_execution(&sid, "../bad").unwrap_err(),
        KernelError::InvalidState(_)
    ));
    assert!(matches!(
        store.claim_execution("missing-session", "c1").unwrap_err(),
        KernelError::SessionNotFound(_)
    ));
}

#[test]
fn recovery_claims_are_bounded_per_claim() {
    let (_dir, store) = setup();
    let sid = store.create("recover").unwrap().id;
    store.claim_execution(&sid, "orig").unwrap();

    let mut previous = "orig".to_string();
    for attempt in 1..=MAX_RECOVERY_ATTEMPTS {
        let id = format!("rec-{attempt}");
        match store.claim_recovery(&sid, &id).unwrap() {
            RecoveryClaimOutcome::Claimed(claim) => {
                assert_eq!(claim.attempt, attempt);
                assert_eq!(claim.recovery_of.as_deref(), Some(previous.as_str()));
                assert_eq!(claim.claim_id, id);
            }
            other => panic!("expected claim, got {other:?}"),
        }
        previous = id;
    }
    let exhausted = store.claim_recovery(&sid, "rec-over").unwrap();
    match exhausted {
        RecoveryClaimOutcome::Exhausted(claim) => {
            assert_eq!(claim.claim_id, previous);
            assert_eq!(claim.attempt, MAX_RECOVERY_ATTEMPTS);
        }
        other => panic!("expected exhausted, got {other:?}"),
    }
    assert!(store.active_claim(&sid).unwrap().is_none());
    let records = store.records(&sid, MAIN_AGENT).unwrap();
    let last = records.last().unwrap();
    assert_eq!(last.kind, "execution_released");
    assert_eq!(last.payload["outcome"], OUTCOME_RECOVERY_EXHAUSTED);
    assert!(matches!(
        store.claim_recovery(&sid, "rec-after").unwrap(),
        RecoveryClaimOutcome::NoClaim
    ));
}

#[test]
fn fork_and_import_do_not_inherit_active_claims() {
    let (_dir, store) = setup();
    let sid = store.create("parent").unwrap().id;
    store.claim_execution(&sid, "live-claim").unwrap();
    let fork = store.fork(&sid, None).unwrap();
    assert!(store.active_claim(&fork.id).unwrap().is_none());
    let doc = store.export(&sid).unwrap();
    let imported = store.import(&doc).unwrap();
    assert!(store.active_claim(&imported.id).unwrap().is_none());
}

#[test]
fn durable_log_cursor_is_exclusive_and_excludes_live_only_kinds() {
    let (_dir, store) = setup();
    assert!(matches!(
        store.events_after("missing", 0).unwrap_err(),
        KernelError::SessionNotFound(_)
    ));
    let sid = store.create("log").unwrap().id;
    let seq1 = store
        .append_event(&sid, MAIN_AGENT, "note", serde_json::json!({"n": 1}))
        .unwrap()
        .seq;
    store
        .append_event(
            &sid,
            MAIN_AGENT,
            "assistant_delta",
            serde_json::json!({"text": "x"}),
        )
        .unwrap();
    let seq3 = store
        .append_event(&sid, MAIN_AGENT, "note", serde_json::json!({"n": 2}))
        .unwrap()
        .seq;
    assert!(is_live_only("assistant_delta"));
    assert!(is_live_only("tool_output"));
    assert!(is_live_only("turn_step"));
    assert!(!is_live_only("note"));

    let all = store.events_after(&sid, 0).unwrap();
    let kinds: Vec<&str> = all.iter().map(|e| e.kind.as_str()).collect();
    assert_eq!(kinds, vec!["session_created", "note", "note"]);
    assert!(all.iter().all(|e| e.kind != "assistant_delta"));

    let after = store.events_after(&sid, seq1).unwrap();
    assert!(after.iter().all(|e| e.seq > seq1));
    assert_eq!(after.last().unwrap().seq, seq3);
    assert_eq!(after.len(), 1);
    assert!(store.events_after(&sid, seq3).unwrap().is_empty());
    assert_eq!(store.log_watermark(&sid).unwrap(), seq3);
    assert_eq!(active_claim_from_records(&sid, &[]), None);
}

#[test]
fn child_agent_claims_are_owned_by_their_job_not_the_session() {
    let (_dir, store) = setup();
    let sid = store.create("parent").unwrap().id;
    store
        .append_agent_event(
            &sid,
            "child-1",
            "execution_claimed",
            serde_json::json!({"claim_id": "child-claim"}),
        )
        .unwrap();
    // Session recovery only sees main-agent claims; a subagent job owns its
    // child's recovery.
    assert!(store.active_claim(&sid).unwrap().is_none());
}
