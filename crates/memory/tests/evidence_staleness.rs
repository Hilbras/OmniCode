//! Evidence hash verification: matching hashes promote to `verified`, file
//! changes demote to `unverified` with `(stale)`, missing files are unknown
//! and non-blake3 hashes are ignored (spec 0022a).

use std::fs;
use std::path::Path;

use omnicode_memory::{
    EvidenceOutcome, MemoryDraft, MemoryEvidence, MemoryStore, Provenance, TrustLevel,
    check_evidence, evidence_for_text, verify_record_evidence,
};
use tempfile::TempDir;

fn open_store() -> (TempDir, MemoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path().join("memory")).unwrap();
    (dir, store)
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, content).unwrap();
}

#[test]
fn matching_evidence_verifies_and_a_file_change_demotes_stale() {
    let (dir, mut store) = open_store();
    let root = dir.path();
    write(root, "docs/plan.md", "the original plan");
    let evidence = evidence_for_text("docs/plan.md", "the original plan", 1);
    let record = store
        .create(
            MemoryDraft::new(
                "the plan says we ship on fridays",
                omnicode_memory::MemoryScope::Global,
                Provenance::Agent,
            )
            .with_evidence(vec![evidence]),
            100,
        )
        .unwrap();
    assert_eq!(record.trust, TrustLevel::Unverified);
    assert!(!record.stale);

    let report = store.refresh_evidence(root, 200).unwrap();
    assert_eq!(report.checked, 1);
    assert_eq!(report.changed, 1);
    assert_eq!(report.unverifiable, 0);
    assert_eq!(report.updated_ids, vec![record.id.clone()]);
    let verified = store.get(&record.id).unwrap().unwrap();
    assert_eq!(verified.trust, TrustLevel::Verified);
    assert!(!verified.stale);
    assert_eq!(verified.updated_at, 200);
    assert!(verified.can_inject(200));
    assert!(verified.can_send_to_provider());

    // A changed file demotes to unverified + stale and disables injection.
    write(root, "docs/plan.md", "a completely different plan");
    let report = store.refresh_evidence(root, 300).unwrap();
    assert_eq!(report.checked, 1);
    assert_eq!(report.changed, 1);
    assert_eq!(report.updated_ids, vec![record.id.clone()]);
    let stale = store.get(&record.id).unwrap().unwrap();
    assert_eq!(stale.trust, TrustLevel::Unverified);
    assert!(stale.stale);
    assert!(stale.is_stale());
    assert_eq!(stale.updated_at, 300);
    assert!(!stale.can_inject(300));
    assert!(stale.can_send_to_provider());
    // Evidence citation keeps the captured hash for audit.
    assert_eq!(stale.evidence[0].hash, verified.evidence[0].hash);
    assert_eq!(stale.evidence[0].captured_at, 1);

    // Re-checking the same changed file is idempotent.
    let report = store.refresh_evidence(root, 400).unwrap();
    assert_eq!(report.checked, 1);
    assert_eq!(report.changed, 0);
    assert!(report.updated_ids.is_empty());
    assert_eq!(store.get(&record.id).unwrap().unwrap().updated_at, 300);

    // Restoring the original content re-verifies and clears stale.
    write(root, "docs/plan.md", "the original plan");
    let report = store.refresh_evidence(root, 500).unwrap();
    assert_eq!(report.changed, 1);
    let restored = store.get(&record.id).unwrap().unwrap();
    assert_eq!(restored.trust, TrustLevel::Verified);
    assert!(!restored.stale);
    assert_eq!(restored.updated_at, 500);
    assert!(restored.can_inject(500));
}

#[test]
fn missing_files_are_unverifiable_and_do_not_demote() {
    let (dir, mut store) = open_store();
    let root = dir.path();
    write(root, "docs/plan.md", "the original plan");
    let record = store
        .create(
            MemoryDraft::new(
                "a claim backed by a file",
                omnicode_memory::MemoryScope::Global,
                Provenance::Agent,
            )
            .with_evidence(vec![evidence_for_text(
                "docs/plan.md",
                "the original plan",
                1,
            )]),
            100,
        )
        .unwrap();
    assert_eq!(store.refresh_evidence(root, 200).unwrap().changed, 1);
    assert_eq!(
        store.get(&record.id).unwrap().unwrap().trust,
        TrustLevel::Verified
    );

    fs::remove_file(root.join("docs/plan.md")).unwrap();
    let report = store.refresh_evidence(root, 300).unwrap();
    assert_eq!(report.checked, 0);
    assert_eq!(report.changed, 0);
    assert_eq!(report.unverifiable, 1);
    let unchanged = store.get(&record.id).unwrap().unwrap();
    assert_eq!(unchanged.trust, TrustLevel::Verified);
    assert!(!unchanged.stale);
    assert_eq!(unchanged.updated_at, 200);

    let check = check_evidence(&unchanged, root);
    assert_eq!(
        check.outcome,
        EvidenceOutcome::Unverifiable(vec!["docs/plan.md".into()])
    );
    assert_eq!(check.unverifiable, vec!["docs/plan.md"]);
}

#[test]
fn non_blake3_hashes_and_empty_evidence_are_ignored() {
    let (dir, mut store) = open_store();
    let root = dir.path();
    write(root, "docs/plan.md", "anything");
    let opaque = store
        .create(
            MemoryDraft::new(
                "a claim backed by an opaque token",
                omnicode_memory::MemoryScope::Global,
                Provenance::Agent,
            )
            .with_evidence(vec![MemoryEvidence {
                path: "docs/plan.md".into(),
                hash: "sha256:deadbeef".into(),
                captured_at: 1,
            }]),
            100,
        )
        .unwrap();
    let plain = store
        .create(
            MemoryDraft::new(
                "a claim without evidence",
                omnicode_memory::MemoryScope::Global,
                Provenance::User,
            ),
            101,
        )
        .unwrap();
    let report = store.refresh_evidence(root, 200).unwrap();
    assert_eq!(report.checked, 0);
    assert_eq!(report.changed, 0);
    assert_eq!(report.unverifiable, 0);
    assert_eq!(
        store.get(&opaque.id).unwrap().unwrap().trust,
        TrustLevel::Unverified
    );
    assert_eq!(
        store.get(&plain.id).unwrap().unwrap().trust,
        TrustLevel::Trusted
    );
    let check = check_evidence(&store.get(&plain.id).unwrap().unwrap(), root);
    assert_eq!(check.outcome, EvidenceOutcome::NoEvidence);
}

#[test]
fn multiple_and_absolute_evidence_paths_are_checked() {
    let (dir, mut store) = open_store();
    let root = dir.path();
    write(root, "docs/a.md", "alpha");
    write(root, "docs/b.md", "beta");
    let absolute = root.join("docs/b.md");
    let evidence = vec![
        evidence_for_text("docs/a.md", "alpha", 1),
        evidence_for_text(absolute.to_string_lossy().into_owned(), "beta", 1),
    ];
    let record = store
        .create(
            MemoryDraft::new(
                "two citations",
                omnicode_memory::MemoryScope::Global,
                Provenance::Agent,
            )
            .with_evidence(evidence),
            100,
        )
        .unwrap();
    let report = store.refresh_evidence(root, 200).unwrap();
    assert_eq!(report.checked, 2);
    assert_eq!(report.changed, 1);
    assert_eq!(
        store.get(&record.id).unwrap().unwrap().trust,
        TrustLevel::Verified
    );

    write(root, "docs/b.md", "beta changed");
    let check = check_evidence(&store.get(&record.id).unwrap().unwrap(), root);
    assert_eq!(check.checked, 2);
    assert!(matches!(check.outcome, EvidenceOutcome::Changed(ref paths) if paths.len() == 1));
    let report = store.refresh_evidence(root, 300).unwrap();
    assert_eq!(report.changed, 1);
    let stale = store.get(&record.id).unwrap().unwrap();
    assert_eq!(stale.trust, TrustLevel::Unverified);
    assert!(stale.stale);

    let mut direct = stale.clone();
    write(root, "docs/b.md", "beta");
    let check = verify_record_evidence(&mut direct, root, 400);
    assert_eq!(check.outcome, EvidenceOutcome::Verified);
    assert_eq!(direct.trust, TrustLevel::Verified);
    assert!(!direct.stale);
}

#[test]
fn evidence_change_demotes_even_system_trust_and_keeps_citation() {
    let (dir, mut store) = open_store();
    let root = dir.path();
    write(root, "policy.md", "policy v1");
    let record = store
        .create(
            MemoryDraft::new(
                "policy statement",
                omnicode_memory::MemoryScope::Global,
                Provenance::System,
            )
            .with_evidence(vec![evidence_for_text("policy.md", "policy v1", 1)]),
            100,
        )
        .unwrap();
    assert_eq!(record.trust, TrustLevel::System);
    assert_eq!(store.refresh_evidence(root, 200).unwrap().changed, 0);
    assert_eq!(
        store.get(&record.id).unwrap().unwrap().trust,
        TrustLevel::System
    );
    write(root, "policy.md", "policy v2");
    let report = store.refresh_evidence(root, 300).unwrap();
    assert_eq!(report.changed, 1);
    let after = store.get(&record.id).unwrap().unwrap();
    assert_eq!(after.trust, TrustLevel::Unverified);
    assert!(after.stale);
    assert!(!after.can_inject(300));
}
