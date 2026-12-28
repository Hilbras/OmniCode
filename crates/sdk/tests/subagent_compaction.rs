//! Compaction footer real subagent snapshot entries (spec 0019d).

use omnicode_sdk::compaction_env::{build_recovery_sections, subagent_snapshot_from_events};
use omnicode_sdk::compaction_footer::{
    POST_COMPACTION_SUBAGENTS_HEADING, SubagentSnapshotConfig, render_subagent_snapshot,
};
use omnicode_sdk::events::SdkEvent;

fn event(kind: &str, payload: serde_json::Value) -> SdkEvent {
    SdkEvent {
        seq: 1,
        kind: kind.into(),
        ts: 0,
        session_id: "s-1".into(),
        agent_id: "main".into(),
        payload,
        hash: String::new(),
    }
}

#[test]
fn events_build_snapshot_entries_and_footer_section() {
    let events = vec![
        event(
            "agent_spawned",
            serde_json::json!({
                "agent_id": "agent-1", "subagent_type": "coder", "description": "implement login",
                "role": "orchestrator", "depth": 1
            }),
        ),
        event(
            "agent_spawned",
            serde_json::json!({
                "agent_id": "agent-2", "subagent_type": "explore", "description": "scan routes",
                "role": "leaf", "depth": 1
            }),
        ),
        event(
            "agent_spawned",
            serde_json::json!({
                "agent_id": "agent-3", "subagent_type": "plan", "description": "draft plan",
                "role": "leaf", "depth": 1
            }),
        ),
        event(
            "agent_completed",
            serde_json::json!({
                "agent_id": "agent-1", "subagent_type": "coder", "description": "implement login",
                "result_preview": "login implemented and tested", "stopped": false
            }),
        ),
        event(
            "agent_completed",
            serde_json::json!({
                "agent_id": "agent-2", "subagent_type": "explore", "description": "scan routes",
                "result_preview": "partial scan", "stopped": true
            }),
        ),
        event(
            "agent_failed",
            serde_json::json!({
                "agent_id": "agent-3", "subagent_type": "plan", "description": "draft plan",
                "error": "model unavailable"
            }),
        ),
    ];
    let entries = subagent_snapshot_from_events(&events);
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0].task_id, "agent-1");
    assert_eq!(entries[0].agent_id.as_deref(), Some("agent-1"));
    assert_eq!(entries[0].subagent_type.as_deref(), Some("coder"));
    assert_eq!(entries[0].description, "implement login");
    assert_eq!(entries[0].status, "completed");
    assert_eq!(
        entries[0].summary.as_deref(),
        Some("login implemented and tested")
    );
    assert_eq!(entries[1].status, "stopped");
    assert_eq!(entries[1].summary.as_deref(), Some("partial scan"));
    assert_eq!(entries[2].status, "failed");
    assert_eq!(entries[2].summary.as_deref(), Some("model unavailable"));

    let rendered = render_subagent_snapshot(&entries, &SubagentSnapshotConfig::default()).unwrap();
    assert!(rendered.contains(POST_COMPACTION_SUBAGENTS_HEADING));
    assert!(rendered.contains(
        "agent-1 \"implement login\" (coder) — completed — login implemented and tested"
    ));
    assert!(rendered.contains("agent-2 \"scan routes\" (explore) — stopped"));
    assert!(rendered.contains("agent-3 \"draft plan\" (plan) — failed — model unavailable"));

    let cwd = std::env::temp_dir();
    let sections = build_recovery_sections(&cwd, &[], &entries);
    let joined = sections.join("\n\n");
    assert!(
        joined.contains(POST_COMPACTION_SUBAGENTS_HEADING),
        "{joined}"
    );
    assert!(
        joined.contains("agent-1 \"implement login\" (coder) — completed"),
        "{joined}"
    );
    let empty = build_recovery_sections(&cwd, &[], &[]);
    assert!(!empty.join("\n").contains(POST_COMPACTION_SUBAGENTS_HEADING));
}
