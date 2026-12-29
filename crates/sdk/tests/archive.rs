//! SDK archive/transfer/revert tests (spec 0023d): staged revert with
//! snapshot/restore/diff and files:false, drift/force, transfer sanitize and
//! conflict error codes through Harness/SessionHandle.

use std::fs;

use omnicode_sdk::history::{FileEntry, FileOp, HistoryStore, TurnRecord};
use omnicode_sdk::{ExportOptions, Harness, ImportOptions, RevertBoundary, RevertRequest};
use serde_json::json;

#[test]
fn revert_staging_restores_files_plan_boundary_and_snapshots() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let harness = Harness::open(&home).unwrap();
    let handle = harness
        .create_session_in("Revert", work.to_str().unwrap())
        .unwrap();
    let id = handle.id();
    handle
        .append_event("prompt_submitted", json!({"text": "plan it"}))
        .unwrap();
    handle
        .append_event(
            "tool_result",
            json!({"name": "ExitPlanMode", "is_error": false}),
        )
        .unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "implement one"}))
        .unwrap();
    handle
        .append_event("assistant_message", json!({"text": "done one"}))
        .unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "implement two"}))
        .unwrap();
    handle
        .append_event("assistant_message", json!({"text": "done two"}))
        .unwrap();

    let file = work.join("file.txt");
    let created = work.join("new.txt");
    fs::write(&file, "v2\n").unwrap();
    fs::write(&created, "new\n").unwrap();
    let file_path = file.canonicalize().unwrap().to_string_lossy().to_string();
    let created_path = created
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .to_string();
    let history = HistoryStore::for_session(&home, &id);
    let blobs = history.blobs();
    let v1 = blobs.put(b"v1\n").unwrap();
    let v2 = blobs.put(b"v2\n").unwrap();
    let new_hash = blobs.put(b"new\n").unwrap();
    history
        .append_turn(TurnRecord {
            turn_seq: 2,
            files: vec![FileEntry {
                path: file_path.clone(),
                before_hash: Some(v1),
                after_hash: Some(v2),
                op: FileOp::Modified,
            }],
        })
        .unwrap();
    history
        .append_turn(TurnRecord {
            turn_seq: 3,
            files: vec![FileEntry {
                path: created_path.clone(),
                before_hash: None,
                after_hash: Some(new_hash),
                op: FileOp::Added,
            }],
        })
        .unwrap();

    let report = handle.revert(RevertRequest::default()).unwrap();
    assert_eq!(report.plan.boundary, RevertBoundary::Plan);
    assert_eq!(report.plan.current_turn, 3);
    assert_eq!(report.plan.target_turn, 1);
    assert_eq!(report.plan.undo_count, 2);
    assert!(report.files_applied);
    assert_eq!(report.restored, vec![file_path.clone()]);
    assert_eq!(report.deleted, vec![created_path.clone()]);
    assert_eq!(fs::read_to_string(&file).unwrap(), "v1\n");
    assert!(!created.exists());
    assert_eq!(report.snapshots.len(), 2);
    assert!(report.snapshots.iter().all(|snapshot| snapshot.existed));
    assert!(
        report
            .snapshots
            .iter()
            .all(|snapshot| snapshot.hash.is_some()),
        "{:?}",
        report.snapshots
    );
    assert!(report.files_diff.contains("-v1"), "{}", report.files_diff);
    assert!(report.files_diff.contains("+v2"), "{}", report.files_diff);
    let events = handle.events().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.kind == "session_undone")
            .count(),
        2
    );
    assert!(events.iter().any(|event| {
        event.kind == "note"
            && event.payload.get("kind").and_then(|value| value.as_str())
                == Some("session_reverted")
    }));

    // Drift refuses without force, then succeeds with force.
    fs::write(&file, "drifted\n").unwrap();
    let error = handle.revert(RevertRequest::default()).unwrap_err();
    assert!(error.message.contains("drifted"), "{}", error.message);
    assert_eq!(fs::read_to_string(&file).unwrap(), "drifted\n");
    let forced = handle
        .revert(RevertRequest {
            turn: None,
            files: true,
            force: true,
        })
        .unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "v1\n");
    assert!(forced.files_applied);
}

#[test]
fn revert_files_false_skips_file_work_and_explicit_turn() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    let harness = Harness::open(&home).unwrap();
    let handle = harness
        .create_session_in("Revert No Files", work.to_str().unwrap())
        .unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "one"}))
        .unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "two"}))
        .unwrap();
    let file = work.join("keep.txt");
    fs::write(&file, "keep\n").unwrap();
    let report = handle
        .revert(RevertRequest {
            turn: Some(1),
            files: false,
            force: false,
        })
        .unwrap();
    assert_eq!(report.plan.boundary, RevertBoundary::Turn);
    assert_eq!(report.plan.undo_count, 1);
    assert!(!report.files_applied);
    assert!(report.snapshots.is_empty());
    assert!(report.restored.is_empty() && report.deleted.is_empty());
    assert_eq!(fs::read_to_string(&file).unwrap(), "keep\n");
    assert_eq!(
        handle
            .events()
            .unwrap()
            .iter()
            .filter(|event| event.kind == "session_undone")
            .count(),
        1
    );
    // No plan boundary and no explicit turn is an error.
    let error = handle.revert(RevertRequest::default()).unwrap_err();
    assert!(
        error.message.contains("no plan boundary"),
        "{}",
        error.message
    );
}

#[test]
fn sdk_archive_transfer_errors_and_encrypted_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let harness = Harness::open(&home).unwrap();
    let handle = harness.create_session("SDK Archive").unwrap();
    let id = handle.id();
    handle
        .append_event(
            "prompt_submitted",
            json!({"text": "token=sk-sdk-transfer-secret"}),
        )
        .unwrap();
    let transfer = harness.export_session_transfer(&id, true).unwrap();
    assert!(transfer.sanitized);
    assert!(
        !serde_json::to_string(&transfer)
            .unwrap()
            .contains("sk-sdk-transfer-secret")
    );
    let error = harness
        .import_session_transfer(&transfer, None, false)
        .unwrap_err();
    assert_eq!(error.code, "import_conflict");
    let replaced = harness
        .import_session_transfer(&transfer, None, true)
        .unwrap();
    assert_eq!(replaced.id, id);

    // Apply conflict surfaces the SDK message_conflict code.
    let target = harness.create_session_in("Target", "").unwrap();
    target
        .append_event("prompt_submitted", json!({"text": "target"}))
        .unwrap();
    let error = harness
        .apply_session_transfer(&target.id(), &transfer)
        .unwrap_err();
    assert_eq!(error.code, "message_conflict");

    // ZIP export -> import into a fresh home.
    let zip_path = dir.path().join("session.zip");
    let exported = harness
        .export_session_zip(
            &id,
            &ExportOptions {
                output: zip_path.clone(),
                include_blobs: false,
                include_global_log: false,
                password: Some("pw".into()),
            },
        )
        .unwrap();
    assert!(exported.encrypted);
    let other_home = dir.path().join("home2");
    let other = Harness::open(&other_home).unwrap();
    let error = other
        .import_session_zip(
            &zip_path,
            &ImportOptions {
                force: false,
                password: Some("bad".into()),
            },
        )
        .unwrap_err();
    assert_eq!(error.code, "wrong_password");
    let imported = other
        .import_session_zip_bytes(
            &fs::read(&zip_path).unwrap(),
            &ImportOptions {
                force: false,
                password: Some("pw".into()),
            },
        )
        .unwrap();
    assert_eq!(imported.meta.id, id);
    let debug_path = dir.path().join("debug.zip");
    let debug = harness
        .export_debug_zip(
            &id,
            &ExportOptions {
                output: debug_path.clone(),
                include_blobs: false,
                include_global_log: false,
                password: None,
            },
        )
        .unwrap();
    assert_eq!(debug.manifest.kind, "debug");
}
