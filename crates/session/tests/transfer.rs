//! Session transfer tests (spec 0023d): sanitize, metadata, import conflict
//! and apply/message conflicts.

use omnicode_session::{
    CONFLICT_SESSION_ID, ImportConflictError, MAIN_AGENT, MessageConflictError, SessionStore,
    SessionTransfer, SessionTransferError, TRANSFER_FORMAT, TransferMessage, TransferProject,
    TransferSession,
};
use serde_json::json;

#[test]
fn transfer_sanitize_metadata_import_and_apply_conflicts() {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    let meta = store.create_in("Transfer", "/proj").unwrap();
    let secret_prompt =
        "please use authorization: bearer SUPERSECRETTOKEN and api_key=sk-transfer-123456";
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            json!({"text": secret_prompt}),
        )
        .unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "tool_call",
            json!({"calls": [
                {"id": "c1", "name": "Read", "args": {"password": "hunter2"}},
                {"id": "c2", "name": "Skill", "args": {"name": "writer"}}
            ]}),
        )
        .unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "tool_result",
            json!({"name": "Read", "is_error": false, "output": "ok"}),
        )
        .unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "tool_result",
            json!({"name": "Skill", "is_error": true, "output": "fail"}),
        )
        .unwrap();

    let sanitized = store.export_transfer(&meta.id, true).unwrap();
    assert!(sanitized.sanitized);
    let text = serde_json::to_string(&sanitized).unwrap();
    for secret in ["SUPERSECRETTOKEN", "sk-transfer-123456", "hunter2"] {
        assert!(!text.contains(secret), "{secret} leaked: {text}");
    }
    assert!(text.contains("[redacted]"));
    let read_tool = sanitized
        .tools
        .iter()
        .find(|tool| tool.name == "Read")
        .unwrap();
    assert_eq!(read_tool.calls, 1);
    assert_eq!(read_tool.errors, 0);
    let skill_tool = sanitized
        .tools
        .iter()
        .find(|tool| tool.name == "Skill")
        .unwrap();
    assert_eq!(skill_tool.errors, 1);
    assert_eq!(sanitized.skills.len(), 1);
    assert_eq!(sanitized.skills[0].name, "writer");
    assert_eq!(sanitized.skills[0].activations, 1);
    let raw = store.export_transfer(&meta.id, false).unwrap();
    assert!(!raw.sanitized);
    assert!(
        serde_json::to_string(&raw)
            .unwrap()
            .contains("SUPERSECRETTOKEN")
    );

    // Import into a fresh home and check id conflict behavior.
    let other = SessionStore::open(dir.path().join("home2")).unwrap();
    let imported = other.import_transfer(&raw, None, false).unwrap();
    assert_eq!(imported.id, meta.id);
    assert_eq!(imported.title, "Transfer");
    assert_eq!(
        other.records(&meta.id, MAIN_AGENT).unwrap().len(),
        store.records(&meta.id, MAIN_AGENT).unwrap().len()
    );
    let error = other.import_transfer(&raw, None, false).unwrap_err();
    assert!(matches!(
        error,
        SessionTransferError::ImportConflict(ImportConflictError { ref kind, .. })
            if kind == CONFLICT_SESSION_ID
    ));
    let replaced = other.import_transfer(&raw, None, true).unwrap();
    assert_eq!(replaced.id, meta.id);

    // Apply into an existing target: duplicate skip, append new, conflict.
    let target = store.create_in("Target", "").unwrap();
    store
        .append_event(
            &target.id,
            MAIN_AGENT,
            "prompt_submitted",
            json!({"text": "target prompt"}),
        )
        .unwrap();
    let target_records = store.records(&target.id, MAIN_AGENT).unwrap();
    let seq = target_records.last().unwrap().seq;
    let mut transfer = SessionTransfer {
        format: TRANSFER_FORMAT.into(),
        exported_at: "2026-01-01T00:00:00Z".into(),
        sanitized: false,
        session: TransferSession {
            id: target.id.clone(),
            title: "Target".into(),
            work_dir: "".into(),
            created_at: "2026-01-01T00:00:00Z".into(),
            updated_at: "2026-01-01T00:00:00Z".into(),
            custom_title: false,
            forked_from: None,
            fork_at_seq: None,
            last_prompt: None,
        },
        messages: vec![
            TransferMessage {
                seq,
                kind: "prompt_submitted".into(),
                ts: target_records.last().unwrap().ts,
                payload: json!({"text": "target prompt"}),
            },
            TransferMessage {
                seq: seq + 1,
                kind: "prompt_submitted".into(),
                ts: 2,
                payload: json!({"text": "applied extra"}),
            },
        ],
        tools: Vec::new(),
        skills: Vec::new(),
        project: TransferProject {
            work_dir: "/proj".into(),
        },
    };
    let report = store.apply_transfer(&target.id, &transfer).unwrap();
    assert_eq!(report.appended, 1);
    assert_eq!(report.skipped, 1);
    assert!(report.project_updated);
    assert_eq!(store.open_session(&target.id).unwrap().work_dir, "/proj");
    let after = store.records(&target.id, MAIN_AGENT).unwrap();
    assert_eq!(after.len(), target_records.len() + 1);
    assert_eq!(after.last().unwrap().payload["text"], "applied extra");

    transfer.messages[0].payload = json!({"text": "different"});
    let error = store.apply_transfer(&target.id, &transfer).unwrap_err();
    assert!(matches!(
        error,
        SessionTransferError::MessageConflict(MessageConflictError { ref message_id, .. })
            if message_id == &format!("{}:{seq}", target.id)
    ));
}
