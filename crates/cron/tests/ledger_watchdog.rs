//! Executions-ledger claim/write-ahead, terminal states and watchdog tests.

use omnicode_cron::{
    ClaimOutcome, Occurrence, OccurrenceLedger, OccurrenceStatus, WatchdogDecision,
    evaluate_watchdog,
};

fn temp_ledger() -> (tempfile::TempDir, OccurrenceLedger) {
    let dir = tempfile::tempdir().unwrap();
    let ledger = OccurrenceLedger::new(dir.path(), "s1");
    (dir, ledger)
}

#[test]
fn ledger_claim_is_write_ahead_and_never_reclaimed() {
    let (_dir, ledger) = temp_ledger();
    assert!(ledger.path().ends_with("sessions/s1/cron-executions.json"));
    assert!(ledger.list().unwrap().is_empty());
    assert!(ledger.get("job", 1000).unwrap().is_none());

    let claimed = ledger
        .claim("job-1", 1000, "owner-a", 500, 600_000)
        .unwrap();
    let ClaimOutcome::Claimed(occ) = claimed else {
        panic!("expected new claim, got {claimed:?}");
    };
    assert_eq!(occ.status, OccurrenceStatus::Claimed);
    assert_eq!(occ.claimed_by.as_deref(), Some("owner-a"));
    assert_eq!(occ.claimed_at, Some(500));
    assert_eq!(occ.claim_expires_at, Some(500 + 1_860_000));
    assert_eq!(occ.last_activity_at, Some(500));
    assert_eq!(occ.fired_at, None);
    let stored = ledger.get("job-1", 1000).unwrap().unwrap();
    assert_eq!(stored, occ);

    // Same owner and any other owner see a held claim; no re-claim.
    for owner in ["owner-a", "owner-b"] {
        let outcome = ledger
            .claim("job-1", 1000, owner, 600_000, 600_000)
            .unwrap();
        match outcome {
            ClaimOutcome::Held(existing) => {
                assert_eq!(existing.claimed_by.as_deref(), Some("owner-a"));
                assert_eq!(existing.claimed_at, Some(500));
            }
            other => panic!("expected Held for {owner}, got {other:?}"),
        }
    }
    // Distinct scheduled_instant is a distinct occurrence.
    let second = ledger
        .claim("job-1", 2000, "owner-b", 700, 600_000)
        .unwrap();
    assert!(matches!(second, ClaimOutcome::Claimed(_)));
    assert_eq!(ledger.list().unwrap().len(), 2);

    // Terminal states are immutable and block any second fire.
    ledger.mark_fired("job-1", 1000, 900).unwrap();
    let fired = ledger.get("job-1", 1000).unwrap().unwrap();
    assert_eq!(fired.status, OccurrenceStatus::Fired);
    assert_eq!(fired.fired_at, Some(900));
    assert_eq!(fired.completed_at, Some(900));
    assert!(matches!(
        ledger
            .claim("job-1", 1000, "owner-c", 901, 600_000)
            .unwrap(),
        ClaimOutcome::AlreadyTerminal(Occurrence {
            status: OccurrenceStatus::Fired,
            ..
        })
    ));
    // Failed is terminal too.
    ledger.mark_failed("job-1", 2000, 950, "boom").unwrap();
    let failed = ledger.get("job-1", 2000).unwrap().unwrap();
    assert_eq!(failed.status, OccurrenceStatus::Failed);
    assert_eq!(failed.error.as_deref(), Some("boom"));
    assert!(matches!(
        ledger
            .claim("job-1", 2000, "owner-c", 951, 600_000)
            .unwrap(),
        ClaimOutcome::AlreadyTerminal(Occurrence {
            status: OccurrenceStatus::Failed,
            ..
        })
    ));
    // Unknown occurrence mutation is a silent no-op (never panics).
    ledger.mark_fired("missing", 1, 2).unwrap();
    ledger.mark_failed("missing", 1, 2, "x").unwrap();
    ledger.touch("missing", 1, 2).unwrap();
}

#[test]
fn heartbeat_extends_lease_inactivity_and_script_timeout_matrix() {
    let (_dir, ledger) = temp_ledger();
    ledger.claim("job", 100, "owner", 0, 600_000).unwrap();

    // Fresh claim is alive.
    let occ = ledger.get("job", 100).unwrap().unwrap();
    assert_eq!(
        evaluate_watchdog(&occ, 1_000, 600_000, 3_600_000),
        WatchdogDecision::Alive
    );

    // Heartbeat at +300 s refreshes activity and extends the claim lease by the
    // original TTL length (expires = now + TTL).
    ledger.touch("job", 100, 300_000).unwrap();
    let touched = ledger.get("job", 100).unwrap().unwrap();
    assert_eq!(touched.last_activity_at, Some(300_000));
    assert_eq!(touched.claim_expires_at, Some(300_000 + 1_860_000));
    assert_eq!(
        evaluate_watchdog(&touched, 899_999, 600_000, 3_600_000),
        WatchdogDecision::Alive
    );
    assert_eq!(
        evaluate_watchdog(&touched, 900_000, 600_000, 3_600_000),
        WatchdogDecision::InactivityExpired
    );

    // Another heartbeat keeps it alive across the 600 s idle limit.
    ledger.touch("job", 100, 1_000_000).unwrap();
    let touched = ledger.get("job", 100).unwrap().unwrap();
    assert_eq!(
        evaluate_watchdog(&touched, 1_500_000, 600_000, 3_600_000),
        WatchdogDecision::Alive
    );

    // Script timeout is a hard cap measured from claim time, even when active.
    assert_eq!(
        evaluate_watchdog(&touched, 3_600_000, 600_000, 3_600_000),
        WatchdogDecision::ScriptTimeout
    );
    // 0 disables inactivity/script checks; a set claim lease still expires.
    let manual = Occurrence {
        job_id: "j".into(),
        scheduled_instant: 1,
        status: OccurrenceStatus::Claimed,
        claimed_by: Some("o".into()),
        claimed_at: Some(0),
        claim_expires_at: Some(1_000),
        last_activity_at: Some(0),
        fired_at: None,
        completed_at: None,
        error: None,
    };
    assert_eq!(
        evaluate_watchdog(&manual, 999, 0, 0),
        WatchdogDecision::Alive
    );
    assert_eq!(
        evaluate_watchdog(&manual, 1_000, 0, 0),
        WatchdogDecision::ClaimExpired
    );
    let mut terminal = manual.clone();
    terminal.status = OccurrenceStatus::Fired;
    assert_eq!(
        evaluate_watchdog(&terminal, 99_999, 1, 1),
        WatchdogDecision::Alive
    );
}

#[test]
fn expire_inactive_marks_timed_out_and_clears_eligibility() {
    let (_dir, ledger) = temp_ledger();
    ledger.claim("job", 1, "owner", 0, 600_000).unwrap();
    let expired = ledger.expire_inactive(600_000, 600_000, 3_600_000).unwrap();
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].status, OccurrenceStatus::TimedOut);
    assert_eq!(
        expired[0].error.as_deref(),
        Some("inactivity watchdog expired")
    );
    assert_eq!(expired[0].completed_at, Some(600_000));
    let stored = ledger.get("job", 1).unwrap().unwrap();
    assert_eq!(stored.status, OccurrenceStatus::TimedOut);
    assert!(
        ledger
            .expire_inactive(700_000, 600_000, 3_600_000)
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        ledger.claim("job", 1, "owner", 700_000, 600_000).unwrap(),
        ClaimOutcome::AlreadyTerminal(Occurrence {
            status: OccurrenceStatus::TimedOut,
            ..
        })
    ));

    // Unlimited inactivity: claim lease never expires; script timeout still applies.
    ledger.claim("job", 2, "owner", 1_000, 0).unwrap();
    let no_ttl = ledger.get("job", 2).unwrap().unwrap();
    assert_eq!(no_ttl.claim_expires_at, None);
    assert!(ledger.expire_inactive(10_000, 0, 0).unwrap().is_empty());
    ledger.touch("job", 2, 3_000_000).unwrap();
    let expired = ledger
        .expire_inactive(1_000 + 3_600_000, 0, 3_600_000)
        .unwrap();
    assert_eq!(expired.len(), 1);
    assert_eq!(expired[0].error.as_deref(), Some("script watchdog timeout"));

    // Heartbeat after terminal does not mutate the row.
    let before = ledger.get("job", 2).unwrap().unwrap();
    ledger.touch("job", 2, 9_999_999).unwrap();
    assert_eq!(ledger.get("job", 2).unwrap().unwrap(), before);
}
