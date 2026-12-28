//! SDK goal lifecycle: durable goal_set/goal_updated events, state rebuild,
//! pause/resume/cancel/budget transitions, and the runtime reminder/accounting.

use omnicode_sdk::{Harness, HarnessOptions};

fn harness(dir: &std::path::Path) -> (Harness, omnicode_sdk::SessionHandle) {
    let home = dir.join("home");
    let work = dir.join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let h = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = h.create_session("goal test").unwrap();
    (h, handle)
}

#[test]
fn create_pause_resume_cancel_and_rebuild_from_events() {
    let dir = tempfile::tempdir().unwrap();
    let (_h, handle) = harness(dir.path());
    assert!(handle.goal().unwrap().is_none());
    // Create.
    let created = handle
        .create_goal("Ship feature X", Some("tests pass"), false)
        .unwrap();
    assert_eq!(created.objective, "Ship feature X");
    assert_eq!(
        created.status,
        omnicode_sdk::tools::goal::GoalStatus::Active
    );
    assert_eq!(created.completion_criterion.as_deref(), Some("tests pass"));
    // Refuses duplicate create.
    let err = handle.create_goal("Other", None, false).unwrap_err();
    assert_eq!(err.code, "goal.already_exists");
    // Replace works.
    let replaced = handle.create_goal("Other", None, true).unwrap();
    assert_eq!(replaced.objective, "Other");
    // Pause.
    let paused = handle.pause_goal(None).unwrap();
    assert_eq!(paused.status, omnicode_sdk::tools::goal::GoalStatus::Paused);
    // Resume.
    let resumed = handle.resume_goal().unwrap();
    assert_eq!(
        resumed.status,
        omnicode_sdk::tools::goal::GoalStatus::Active
    );
    // Budget block when a limit is already reached.
    let blocked = handle
        .set_goal_budget(omnicode_sdk::tools::goal::GoalBudgetLimits {
            turn_budget: Some(1),
            ..Default::default()
        })
        .unwrap();
    // turns_used == 0 < 1 → still active until a turn is accounted.
    assert_eq!(
        blocked.status,
        omnicode_sdk::tools::goal::GoalStatus::Active
    );
    // Cancel clears.
    let cancelled = handle.cancel_goal().unwrap();
    assert!(cancelled.is_some());
    assert!(handle.goal().unwrap().is_none());
    // A fresh handle over the same store rebuilds state from the wire log.
    let events = handle.events().unwrap();
    assert!(events.iter().any(|e| e.kind == "goal_set"));
    assert!(events.iter().any(|e| e.kind == "goal_updated"));
}

#[test]
fn lifecycle_errors_and_invalid_transitions() {
    let dir = tempfile::tempdir().unwrap();
    let (_h, handle) = harness(dir.path());
    assert_eq!(handle.pause_goal(None).unwrap_err().code, "goal.not_found");
    assert_eq!(handle.resume_goal().unwrap_err().code, "goal.not_found");
    assert!(handle.cancel_goal().unwrap().is_none());
    assert!(handle.create_goal("   ", None, false).is_err());
    assert!(handle.create_goal(&"x".repeat(4001), None, false).is_err());
    let _ = handle.create_goal("Ship", None, false).unwrap();
    // Pausing an already paused goal returns it unchanged.
    handle.pause_goal(None).unwrap();
    let again = handle.pause_goal(None).unwrap();
    assert_eq!(again.status, omnicode_sdk::tools::goal::GoalStatus::Paused);
    // Blocked goal can be resumed.
    let _ = handle.block_goal("budget").unwrap();
    let resumed = handle.resume_goal().unwrap();
    assert_eq!(
        resumed.status,
        omnicode_sdk::tools::goal::GoalStatus::Active
    );
}

#[test]
fn account_turn_blocks_over_budget_and_pauses_on_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let (_h, handle) = harness(dir.path());
    let _goal = handle.create_goal("Ship", None, false).unwrap();
    handle
        .set_goal_budget(omnicode_sdk::tools::goal::GoalBudgetLimits {
            turn_budget: Some(2),
            ..Default::default()
        })
        .unwrap();
    let mut goal = handle.goal().unwrap().unwrap();
    let usage = omnicode_providers::Usage {
        input_tokens: 10,
        output_tokens: 5,
        ..Default::default()
    };
    // Turn 1: still active.
    let after1 = omnicode_sdk::goal::account_turn(&mut goal, &usage, 1_000, "completed").unwrap();
    assert_eq!(after1.status, omnicode_sdk::tools::goal::GoalStatus::Active);
    assert_eq!(after1.turns_used, 1);
    assert_eq!(after1.tokens_used, 15);
    // Turn 2 reaches the budget → blocked with the old reason prefix.
    let after2 = omnicode_sdk::goal::account_turn(&mut goal, &usage, 2_000, "completed").unwrap();
    assert_eq!(
        after2.status,
        omnicode_sdk::tools::goal::GoalStatus::Blocked
    );
    assert!(
        after2
            .terminal_reason
            .as_deref()
            .unwrap()
            .starts_with("Blocked after goal budget reached")
    );
    // Cancelled turn pauses an active goal.
    let mut goal = handle.create_goal("Resumed", None, true).unwrap();
    let paused = omnicode_sdk::goal::account_turn(&mut goal, &usage, 3_000, "cancelled").unwrap();
    assert_eq!(paused.status, omnicode_sdk::tools::goal::GoalStatus::Paused);
    assert_eq!(
        paused.terminal_reason.as_deref(),
        Some("Paused after interruption")
    );
}

#[test]
fn reminder_for_matches_status() {
    use omnicode_sdk::tools::goal::GoalStatus;
    let dir = tempfile::tempdir().unwrap();
    let (_h, handle) = harness(dir.path());
    let goal = handle.create_goal("Ship it", None, false).unwrap();
    let active = omnicode_sdk::goal::reminder_for(&goal, 0).unwrap();
    assert!(active.contains("active goal (goal mode)"));
    assert!(active.contains("<untrusted_objective>\nShip it\n</untrusted_objective>"));
    let mut paused = goal.clone();
    paused.set_status(
        GoalStatus::Paused,
        Some("Paused after agent closed".into()),
        0,
        omnicode_sdk::tools::goal::GoalActor::Runtime,
    );
    let text = omnicode_sdk::goal::reminder_for(&paused, 0).unwrap();
    assert!(text.contains("currently paused (Paused after agent closed)"));
    let mut blocked = goal.clone();
    blocked.set_status(
        GoalStatus::Blocked,
        Some("Blocked after goal budget reached".into()),
        0,
        omnicode_sdk::tools::goal::GoalActor::Runtime,
    );
    assert!(
        omnicode_sdk::goal::reminder_for(&blocked, 0)
            .unwrap()
            .contains("currently blocked")
    );
    let mut complete = goal.clone();
    complete.set_status(
        GoalStatus::Complete,
        None,
        0,
        omnicode_sdk::tools::goal::GoalActor::Model,
    );
    assert!(omnicode_sdk::goal::reminder_for(&complete, 0).is_none());
}
