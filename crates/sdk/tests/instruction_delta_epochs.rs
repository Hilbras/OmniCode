//! Instruction delta epochs, fork/move/revert rules, and serialization stability.

use std::collections::BTreeMap;
use std::fs;

use omnicode_config::Config;
use omnicode_providers::Role;
use omnicode_sdk::events::SdkEvent;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::instruction_delta::{self, content_hash, state_from_events};
use omnicode_sdk::{Harness, runtime_history};

fn ev(seq: u64, kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq,
        kind: kind.into(),
        ts: 0,
        session_id: "s-test".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

fn delta(pairs: &[(&str, &str)]) -> serde_json::Value {
    let map: BTreeMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    serde_json::to_value(map).unwrap()
}

fn setup() -> (
    tempfile::TempDir,
    Harness,
    omnicode_sdk::SessionHandle,
    std::path::PathBuf,
) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("instructions").unwrap();
    (dir, harness, handle, work)
}

#[test]
fn fork_move_and_revert_rules() {
    let h1 = content_hash("v1");
    let h2 = content_hash("v2");

    // Move retains state (no epoch/baseline reset).
    let base = vec![
        ev(1, "prompt_submitted", serde_json::json!({"text": "p"})),
        ev(
            2,
            "instructions_updated",
            serde_json::json!({"initial": true, "delta": delta(&[("a", &h1)])}),
        ),
        ev(
            3,
            "instructions_updated",
            serde_json::json!({"delta": delta(&[("a", &h2)]), "text": "v2"}),
        ),
    ];
    let before_move = state_from_events(&base).unwrap();
    let mut moved = base.clone();
    moved.push(ev(
        4,
        "session_moved",
        serde_json::json!({"work_dir": "/new"}),
    ));
    assert_eq!(state_from_events(&moved).unwrap(), before_move);

    // Fork adopts the newest values as baseline and starts an epoch at the fork end.
    let mut forked = base.clone();
    forked.push(ev(
        4,
        "session_forked",
        serde_json::json!({"parent": "s-parent", "at_seq": null}),
    ));
    let state = state_from_events(&forked).unwrap();
    assert_eq!(state.epoch_start, 4);
    assert_eq!(state.baseline.get("a"), Some(&h2));
    assert_eq!(state.current.get("a"), Some(&h2));

    // Revert keeps the baseline and drops the update only when it removed an update.
    let mut undone = vec![
        ev(1, "prompt_submitted", serde_json::json!({"text": "one"})),
        ev(
            2,
            "instructions_updated",
            serde_json::json!({"initial": true, "delta": delta(&[("a", &h1)])}),
        ),
        ev(3, "prompt_submitted", serde_json::json!({"text": "two"})),
        ev(
            4,
            "instructions_updated",
            serde_json::json!({"delta": delta(&[("a", &h2)]), "text": "v2"}),
        ),
        ev(5, "session_undone", serde_json::json!({"turn": 2})),
    ];
    let reverted = state_from_events(&undone).unwrap();
    assert_eq!(reverted.baseline.get("a"), Some(&h1));
    assert_eq!(reverted.current.get("a"), Some(&h1));
    assert_eq!(reverted.epoch_start, 2);

    // Undoing a turn without an instruction update leaves state identical.
    let mut no_update = vec![
        ev(1, "prompt_submitted", serde_json::json!({"text": "one"})),
        ev(
            2,
            "instructions_updated",
            serde_json::json!({"initial": true, "delta": delta(&[("a", &h1)])}),
        ),
        ev(3, "prompt_submitted", serde_json::json!({"text": "two"})),
        ev(4, "assistant_message", serde_json::json!({"text": "ok"})),
    ];
    let before_undo = state_from_events(&no_update).unwrap();
    no_update.push(ev(5, "session_undone", serde_json::json!({"turn": 2})));
    assert_eq!(state_from_events(&no_update).unwrap(), before_undo);

    // Reverting the turn that established the baseline clears it (removed an update).
    undone.truncate(3);
    undone.push(ev(4, "session_undone", serde_json::json!({"turn": 1})));
    let cleared = state_from_events(&[undone[0].clone(), undone[1].clone(), undone[3].clone()]);
    assert!(cleared.is_none());
}

#[test]
fn fork_adopts_parent_newest_baseline_through_store() {
    let (_dir, harness, handle, work) = setup();
    let config = Config::default();
    fs::write(work.join("AGENTS.md"), "V1-RULE").unwrap();
    instruction_delta::sync_before_delivery(&handle, &config, &work, None)
        .unwrap()
        .expect("baseline");
    handle
        .append_event("prompt_submitted", serde_json::json!({"text": "hi"}))
        .unwrap();
    fs::write(work.join("AGENTS.md"), "V2-RULE").unwrap();
    instruction_delta::sync_before_delivery(&handle, &config, &work, None)
        .unwrap()
        .expect("update");

    let child = harness.fork_session(&handle.id(), None).unwrap();
    let child_events = child.events().unwrap();
    let fork_seq = child_events
        .iter()
        .find(|e| e.kind == "session_forked")
        .unwrap()
        .seq;
    let state = state_from_events(&child_events).unwrap();
    assert_eq!(state.epoch_start, fork_seq);
    assert_eq!(state.baseline, state.current);
    let baseline = instruction_delta::baseline_values(&child, &child_events)
        .unwrap()
        .unwrap();
    assert!(
        baseline["agents"].contains("V2-RULE"),
        "{:?}",
        baseline["agents"]
    );
    // Copied messages through the boundary include the chronological update.
    let history = runtime_history::history_from_events(&child_events);
    assert!(
        history
            .iter()
            .any(|m| m.role == Role::System && m.text().contains("V2-RULE"))
    );
}

#[test]
fn event_serialization_is_stable() {
    let (_dir, harness, handle1, work) = setup();
    let handle2 = harness.create_session("instructions-2").unwrap();
    fs::write(work.join("AGENTS.md"), "SAME-RULE").unwrap();
    fs::write(work.join("skills.txt"), "skill-list").unwrap();
    let config = Config::default();
    let first1 =
        instruction_delta::sync_before_delivery(&handle1, &config, &work, Some("skill-list"))
            .unwrap()
            .unwrap();
    let first2 =
        instruction_delta::sync_before_delivery(&handle2, &config, &work, Some("skill-list"))
            .unwrap()
            .unwrap();
    assert_eq!(
        serde_json::to_string(&first1.payload).unwrap(),
        serde_json::to_string(&first2.payload).unwrap()
    );
    let text1 = first1.payload["delta"].to_string();
    assert!(text1.find("\"agents\"").unwrap() < text1.find("\"identity\"").unwrap());

    fs::write(work.join("AGENTS.md"), "CHANGED-RULE").unwrap();
    let upd1 =
        instruction_delta::sync_before_delivery(&handle1, &config, &work, Some("skill-list"))
            .unwrap()
            .unwrap();
    let upd2 =
        instruction_delta::sync_before_delivery(&handle2, &config, &work, Some("skill-list"))
            .unwrap()
            .unwrap();
    assert_eq!(
        serde_json::to_string(&upd1.payload).unwrap(),
        serde_json::to_string(&upd2.payload).unwrap()
    );
    assert!(
        upd1.payload["text"]
            .as_str()
            .unwrap()
            .contains("CHANGED-RULE")
    );
}
