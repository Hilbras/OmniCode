//! File history tests (spec 0023a): snapshots, restore, drift, missing
//! snapshots, retention, diff bounds, lock/orphan identity and git checkpoints.

use std::fs;

use omnicode_history::{
    DirIdentity, FileEntry, FileOp, GitCheckpointStore, HistoryError, HistoryStore,
    RetentionPolicy, StoreIdentity, StoreLock, TurnRecord, TurnRecorder, diff_text,
    orphan_prunable, parse_restore_args, prune_orphan_stores, prune_records, record_identity,
    render_file_diff, restore_turn, turn_diff,
};

fn setup() -> (tempfile::TempDir, HistoryStore, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let store = HistoryStore::for_session(&home, "s-test");
    (dir, store, work)
}

fn abs(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn write_edit_restore_roundtrip_and_dedupe() {
    let (_dir, store, work) = setup();
    let file = work.join("a.txt");
    fs::write(&file, "one\n").unwrap();

    let rec = TurnRecorder::new(store.clone(), 1, &work);
    rec.before_write(&abs(&file)).unwrap();
    fs::write(&file, "two\n").unwrap();
    // Repeated before_write stays the turn's initial pre-image.
    rec.before_write(&abs(&file)).unwrap();
    let record = rec.finish().unwrap().expect("turn 1 record");
    assert_eq!(record.turn_seq, 1);
    assert_eq!(record.files.len(), 1);
    assert_eq!(record.files[0].path, abs(&file));
    assert_eq!(record.files[0].op, FileOp::Modified);
    assert_ne!(record.files[0].before_hash, record.files[0].after_hash);

    // Unchanged touched files are deduped and produce no record.
    let unchanged = work.join("same.txt");
    fs::write(&unchanged, "same\n").unwrap();
    let rec2 = TurnRecorder::new(store.clone(), 2, &work);
    rec2.before_write(&abs(&unchanged)).unwrap();
    assert!(rec2.finish().unwrap().is_none());
    assert_eq!(store.read_turns().unwrap().len(), 1);

    let rec3 = TurnRecorder::new(store.clone(), 2, &work);
    rec3.before_write(&abs(&file)).unwrap();
    fs::write(&file, "three\n").unwrap();
    let record2 = rec3.finish().unwrap().expect("turn 2 record");
    assert_eq!(record2.files[0].op, FileOp::Modified);

    // Latest (turn 2) restores "two".
    let report = restore_turn(&store, None, None, false, &work).unwrap();
    assert_eq!(report.turn_seq, 2);
    assert_eq!(fs::read_to_string(&file).unwrap(), "two\n");
    // Turn 1 restores "one".
    let report = restore_turn(&store, Some(1), None, false, &work).unwrap();
    assert_eq!(report.turn_seq, 1);
    assert_eq!(fs::read_to_string(&file).unwrap(), "one\n");
    assert!(report.render().contains("Restored turn 1"));
}

#[test]
fn created_files_are_deleted_and_deleted_files_restored() {
    let (_dir, store, work) = setup();
    let created = work.join("new.txt");
    let rec = TurnRecorder::new(store.clone(), 1, &work);
    rec.before_write(&abs(&created)).unwrap();
    fs::write(&created, "brand new\n").unwrap();
    let record = rec.finish().unwrap().unwrap();
    assert_eq!(record.files[0].op, FileOp::Added);
    assert!(record.files[0].before_hash.is_none());
    assert!(record.files[0].after_hash.is_some());

    let report = restore_turn(&store, Some(1), None, false, &work).unwrap();
    assert_eq!(
        report.files[0].outcome,
        omnicode_history::RestoreOutcome::Deleted
    );
    assert!(!created.exists());

    let deleted = work.join("old.txt");
    fs::write(&deleted, "old content\n").unwrap();
    let rec2 = TurnRecorder::new(store.clone(), 2, &work);
    rec2.before_write(&abs(&deleted)).unwrap();
    fs::remove_file(&deleted).unwrap();
    let record2 = rec2.finish().unwrap().unwrap();
    assert_eq!(record2.files[0].op, FileOp::Deleted);
    assert!(record2.files[0].before_hash.is_some());
    assert!(record2.files[0].after_hash.is_none());

    let report = restore_turn(&store, Some(2), None, false, &work).unwrap();
    assert_eq!(
        report.files[0].outcome,
        omnicode_history::RestoreOutcome::Restored
    );
    assert_eq!(fs::read_to_string(&deleted).unwrap(), "old content\n");
}

#[test]
fn drift_refuses_without_force_and_force_overwrites() {
    let (_dir, store, work) = setup();
    let file = work.join("drift.txt");
    fs::write(&file, "v1\n").unwrap();
    let rec = TurnRecorder::new(store.clone(), 1, &work);
    rec.before_write(&abs(&file)).unwrap();
    fs::write(&file, "v2\n").unwrap();
    rec.finish().unwrap();

    let rec2 = TurnRecorder::new(store.clone(), 2, &work);
    rec2.before_write(&abs(&file)).unwrap();
    fs::write(&file, "v3\n").unwrap();
    rec2.finish().unwrap();

    fs::write(&file, "external drift\n").unwrap();
    let error = restore_turn(&store, Some(2), None, false, &work).unwrap_err();
    assert!(
        matches!(&error, HistoryError::Drift { path, .. } if path == &abs(&file)),
        "{error:?}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "external drift\n");

    restore_turn(&store, Some(2), None, true, &work).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "v2\n");
}

#[test]
fn missing_snapshot_is_a_typed_error() {
    let (_dir, store, work) = setup();
    let file = work.join("missing.txt");
    fs::write(&file, "after\n").unwrap();
    store
        .append_turn(TurnRecord {
            turn_seq: 7,
            files: vec![FileEntry {
                path: abs(&file),
                before_hash: Some("missing-blob-hash".into()),
                after_hash: None,
                op: FileOp::Modified,
            }],
        })
        .unwrap();
    let error = restore_turn(&store, Some(7), None, false, &work).unwrap_err();
    assert!(
        matches!(&error, HistoryError::MissingSnapshot { turn: 7, path } if path == &abs(&file)),
        "{error:?}"
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), "after\n");

    let missing_turn = restore_turn(&store, Some(99), None, false, &work).unwrap_err();
    assert_eq!(missing_turn, HistoryError::MissingTurn { turn: 99 });
    // Unknown path in an existing turn is also a typed missing snapshot.
    let rec = TurnRecorder::new(store.clone(), 8, &work);
    rec.before_write(&abs(&file)).unwrap();
    fs::write(&file, "changed\n").unwrap();
    rec.finish().unwrap();
    let err = restore_turn(&store, Some(8), Some(&["other.txt".into()]), false, &work).unwrap_err();
    assert!(matches!(err, HistoryError::MissingSnapshot { turn: 8, .. }));
}

#[test]
fn retention_prunes_oldest_turns() {
    let (_dir, store, work) = setup();
    let file = work.join("r.txt");
    for turn in 1..=4u64 {
        let rec =
            TurnRecorder::new(store.clone(), turn, &work).with_policy(RetentionPolicy::new(2));
        rec.before_write(&abs(&file)).unwrap();
        fs::write(&file, format!("turn {turn}\n")).unwrap();
        rec.finish().unwrap();
    }
    let turns = store.read_turns().unwrap();
    assert_eq!(
        turns.iter().map(|r| r.turn_seq).collect::<Vec<_>>(),
        vec![3, 4]
    );
    let status = store.status().unwrap();
    assert_eq!(status.turns, 2);
    assert_eq!(status.oldest_turn, Some(3));
    assert_eq!(status.newest_turn, Some(4));

    let mut records = vec![
        TurnRecord {
            turn_seq: 1,
            files: vec![],
        },
        TurnRecord {
            turn_seq: 2,
            files: vec![],
        },
        TurnRecord {
            turn_seq: 3,
            files: vec![],
        },
    ];
    assert_eq!(prune_records(&mut records, RetentionPolicy::new(1)), 2);
    assert_eq!(records[0].turn_seq, 3);
}

#[test]
fn diff_render_is_bounded_and_reports_binary() {
    let text = diff_text("a\nb\n", "a\nc\n", 1000);
    assert!(text.contains("-b"), "{text}");
    assert!(text.contains("+c"), "{text}");
    let bounded = diff_text(&"old line\n".repeat(200), &"new line\n".repeat(200), 80);
    assert!(bounded.chars().count() <= 80, "{}", bounded.chars().count());
    assert!(bounded.contains("truncated"), "{bounded}");
    let binary = render_file_diff("blob.bin", Some(&[0xff, 0x00]), Some(&[0xfe]), 1000);
    assert!(binary.contains("Binary file blob.bin changed"));

    let (_dir, store, work) = setup();
    let file = work.join("d.txt");
    fs::write(&file, "old\n").unwrap();
    let rec = TurnRecorder::new(store.clone(), 1, &work);
    rec.before_write(&abs(&file)).unwrap();
    fs::write(&file, "new\n").unwrap();
    rec.finish().unwrap();
    let rendered = turn_diff(&store, 1, 1000).unwrap();
    assert!(rendered.contains("--- a/"), "{rendered}");
    assert!(rendered.contains("-old"), "{rendered}");
    assert!(rendered.contains("+new"), "{rendered}");
}

#[test]
fn restore_arg_parser_handles_orders_and_rejects_bad_input() {
    assert_eq!(
        parse_restore_args("").unwrap(),
        omnicode_history::RestoreArgs {
            turn: None,
            force: false
        }
    );
    assert_eq!(
        parse_restore_args("3 --force").unwrap(),
        omnicode_history::RestoreArgs {
            turn: Some(3),
            force: true
        }
    );
    assert_eq!(
        parse_restore_args("--force 3").unwrap(),
        omnicode_history::RestoreArgs {
            turn: Some(3),
            force: true
        }
    );
    assert!(parse_restore_args("bogus").is_err());
    assert!(parse_restore_args("1 --bogus").is_err());
    assert!(parse_restore_args("1 2").is_err());
}

#[test]
fn store_lock_maintenance_and_orphan_pruning_matrix() {
    let (_dir, store, _work) = setup();
    let lock = store.lock().unwrap();
    assert!(StoreLock::is_held(store.root()));
    assert!(matches!(
        store.maintenance(RetentionPolicy::default()),
        Err(HistoryError::Locked(_))
    ));
    drop(lock);
    assert!(!StoreLock::is_held(store.root()));

    fs::create_dir_all(store.root()).unwrap();
    fs::write(store.root().join(".tmp-stale"), "x").unwrap();
    let report = store.maintenance(RetentionPolicy::default()).unwrap();
    assert_eq!(report.cleaned_temp_files, 1);

    let identity = StoreIdentity {
        worktree: "/mnt/usb/project".into(),
        parent_dev: 7,
        parent_ino: 11,
    };
    let same = Some(DirIdentity { dev: 7, ino: 11 });
    assert!(orphan_prunable(&identity, same, false));
    assert!(!orphan_prunable(&identity, same, true));
    assert!(!orphan_prunable(&identity, None, false));
    assert!(!orphan_prunable(
        &identity,
        Some(DirIdentity { dev: 8, ino: 11 }),
        false
    ));
    assert!(!orphan_prunable(
        &identity,
        Some(DirIdentity { dev: 7, ino: 12 }),
        false
    ));

    // End-to-end orphan store pruning with real parent identity.
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("volume");
    fs::create_dir_all(&parent).unwrap();
    let root = dir.path().join("stores");
    let orphan_store = root.join("orphan");
    let live_store = root.join("live");
    let orphan_tree = parent.join("gone");
    let live_tree = parent.join("still-here");
    fs::create_dir_all(&live_tree).unwrap();
    record_identity(&orphan_store, &orphan_tree).unwrap();
    record_identity(&live_store, &live_tree).unwrap();
    let removed = prune_orphan_stores(&root).unwrap();
    assert_eq!(removed, vec![abs(&orphan_store)]);
    assert!(!orphan_store.exists());
    assert!(live_store.exists());
}

#[test]
fn git_checkpoint_store_uses_shared_refs_when_git_exists() {
    if !GitCheckpointStore::available() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    fs::create_dir_all(&work).unwrap();
    fs::write(work.join("a.txt"), "one\n").unwrap();
    let store = GitCheckpointStore::new(&work, dir.path().join("git-store"));
    let first = store.checkpoint("turn-1").unwrap();
    assert_eq!(first.len(), 40, "{first}");
    fs::write(work.join("a.txt"), "two\n").unwrap();
    let second = store.checkpoint("turn-2").unwrap();
    assert_ne!(first, second);
    let listed = store.list().unwrap();
    assert_eq!(
        listed.iter().map(|c| c.label.as_str()).collect::<Vec<_>>(),
        vec!["turn-1", "turn-2"]
    );
    assert!(store.remove("turn-1").unwrap());
    assert!(!store.remove("turn-1").unwrap());
    assert_eq!(store.list().unwrap().len(), 1);
    assert!(store.checkpoint("../escape").is_err());
}
