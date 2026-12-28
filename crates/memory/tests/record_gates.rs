//! Injection/provider visibility matrix and content/tag/evidence/scope
//! validation limits (spec 0022a).

use omnicode_memory::{
    MemoryDraft, MemoryError, MemoryRecord, MemoryScope, MemoryStatus, MemoryStore, Provenance,
    Retention, Sensitivity, TrustLevel,
};
use tempfile::TempDir;

fn open_store() -> (TempDir, MemoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path().join("memory")).unwrap();
    (dir, store)
}

fn synthetic_record(
    trust: TrustLevel,
    status: MemoryStatus,
    sensitivity: Sensitivity,
    retention: Retention,
    expires_at: Option<i64>,
) -> MemoryRecord {
    MemoryRecord {
        id: "mem_matrix".into(),
        content: "matrix row".into(),
        scope: MemoryScope::Global,
        scope_key: "global".into(),
        trust,
        sensitivity,
        status,
        provenance: Provenance::Agent,
        evidence: Vec::new(),
        created_at: 0,
        updated_at: 0,
        last_used_at: None,
        retention,
        legal_hold: false,
        tags: Vec::new(),
        superseded_by: None,
        stale: false,
        expires_at,
    }
}

#[test]
fn can_inject_and_can_send_to_provider_matrix() {
    let trusts = [
        TrustLevel::Unverified,
        TrustLevel::Trusted,
        TrustLevel::Verified,
        TrustLevel::System,
    ];
    let statuses = [
        MemoryStatus::Active,
        MemoryStatus::Superseded,
        MemoryStatus::Expired,
        MemoryStatus::Invalidated,
    ];
    let sensitivities = [Sensitivity::Normal, Sensitivity::Secret];
    let now = 1_000;
    for trust in trusts {
        for status in statuses {
            for sensitivity in sensitivities {
                for (retention, expires_at, expired) in [
                    (Retention::Persistent, None, false),
                    (Retention::Persistent, Some(now), true),
                    (Retention::Persistent, Some(now + 1), false),
                    (Retention::Pinned, Some(0), false),
                ] {
                    let record =
                        synthetic_record(trust, status, sensitivity, retention, expires_at);
                    let expected_inject = trust.is_trusted_or_higher()
                        && status == MemoryStatus::Active
                        && !expired
                        && sensitivity != Sensitivity::Secret;
                    assert_eq!(
                        record.can_inject(now),
                        expected_inject,
                        "trust={trust:?} status={status:?} sens={sensitivity:?} exp={expires_at:?}"
                    );
                    assert_eq!(
                        record.can_send_to_provider(),
                        sensitivity != Sensitivity::Secret
                    );
                    assert!(!record.is_stale());
                    assert_eq!(record.trust_rank(), trust.rank());
                }
            }
        }
    }
}

#[test]
fn content_tag_evidence_and_scope_limits_are_enforced() {
    let (_dir, mut store) = open_store();
    for bad in ["", "   \n\t "] {
        let error = store
            .create(
                MemoryDraft::new(bad, MemoryScope::Global, Provenance::Agent),
                1,
            )
            .unwrap_err();
        assert!(matches!(error, MemoryError::EmptyContent));
    }
    let long = "x".repeat(4001);
    let error = store
        .create(
            MemoryDraft::new(long, MemoryScope::Global, Provenance::Agent),
            1,
        )
        .unwrap_err();
    assert!(matches!(
        error,
        MemoryError::ContentTooLong {
            max: 4000,
            got: 4001
        }
    ));
    // Limit is Unicode characters, not bytes.
    let unicode = "é".repeat(4000);
    assert_eq!(unicode.len(), 8000);
    let ok = store
        .create(
            MemoryDraft::new(unicode, MemoryScope::Global, Provenance::Agent),
            2,
        )
        .unwrap();
    assert_eq!(ok.content.chars().count(), 4000);

    let tags: Vec<String> = (0..33).map(|i| format!("tag{i}")).collect();
    let error = store
        .create(
            MemoryDraft::new("tags", MemoryScope::Global, Provenance::Agent).with_tags(tags),
            3,
        )
        .unwrap_err();
    assert!(matches!(error, MemoryError::TooManyTags { max: 32 }));
    let error = store
        .create(
            MemoryDraft::new("tag", MemoryScope::Global, Provenance::Agent)
                .with_tags(vec!["x".repeat(65)]),
            3,
        )
        .unwrap_err();
    assert!(matches!(error, MemoryError::InvalidTag(_)));
    let error = store
        .create(
            MemoryDraft::new("tag", MemoryScope::Global, Provenance::Agent)
                .with_tags(vec!["  ".into()]),
            3,
        )
        .unwrap_err();
    assert!(matches!(error, MemoryError::InvalidTag(_)));

    let evidence: Vec<_> = (0..33)
        .map(|i| omnicode_memory::evidence_for_text(format!("f{i}"), "content", 1))
        .collect();
    let error = store
        .create(
            MemoryDraft::new("ev", MemoryScope::Global, Provenance::Agent).with_evidence(evidence),
            4,
        )
        .unwrap_err();
    assert!(matches!(error, MemoryError::TooManyEvidence { max: 32 }));
    let error = store
        .create(
            MemoryDraft::new("ev", MemoryScope::Global, Provenance::Agent).with_evidence(vec![
                omnicode_memory::MemoryEvidence {
                    path: "".into(),
                    hash: "blake3:abc".into(),
                    captured_at: 1,
                },
            ]),
            4,
        )
        .unwrap_err();
    assert!(matches!(error, MemoryError::InvalidEvidence(_)));
    let error = store
        .create(
            MemoryDraft::new(
                "scope without id",
                MemoryScope::Repository {
                    repository_id: "  ".into(),
                },
                Provenance::Agent,
            ),
            5,
        )
        .unwrap_err();
    assert!(matches!(error, MemoryError::InvalidScope(_)));

    let created = store
        .create(
            MemoryDraft::new(
                "  trimmed content  ",
                MemoryScope::Global,
                Provenance::Agent,
            )
            .with_tags(vec!["  alpha ".into(), "beta".into()]),
            6,
        )
        .unwrap();
    assert_eq!(created.content, "trimmed content");
    assert_eq!(created.tags, vec!["alpha", "beta"]);
    assert!(created.id.starts_with("mem_"));
    assert_eq!(created.id.len(), "mem_".len() + 8);
    assert_eq!(created.created_at, 6);
    assert_eq!(created.updated_at, 6);
    assert_eq!(created.status, MemoryStatus::Active);
    assert_eq!(created.retention, Retention::Persistent);
    assert_eq!(created.sensitivity, Sensitivity::Normal);
    assert!(!created.legal_hold);
    assert_eq!(created.superseded_by, None);
    assert_eq!(created.last_used_at, None);
}
