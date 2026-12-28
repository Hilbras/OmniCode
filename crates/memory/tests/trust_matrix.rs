//! Full trust matrix: initial trust, promotion matrix, store ladder
//! enforcement and agent-authoring pins (spec 0022a).

use omnicode_memory::{
    MemoryDraft, MemoryError, MemoryScope, MemoryStore, Provenance, TrustActor, TrustLevel,
    initial_trust, may_promote,
};
use tempfile::TempDir;

fn open_store() -> (TempDir, MemoryStore) {
    let dir = tempfile::tempdir().unwrap();
    let store = MemoryStore::open(dir.path().join("memory")).unwrap();
    (dir, store)
}

#[test]
fn trust_levels_order_and_initial_provenance_are_pinned() {
    assert_eq!(TrustLevel::Unverified.rank(), 0);
    assert_eq!(TrustLevel::Trusted.rank(), 1);
    assert_eq!(TrustLevel::Verified.rank(), 2);
    assert_eq!(TrustLevel::System.rank(), 3);
    assert!(!TrustLevel::Unverified.is_trusted_or_higher());
    assert!(TrustLevel::Trusted.is_trusted_or_higher());
    assert!(TrustLevel::Verified.is_trusted_or_higher());
    assert!(TrustLevel::System.is_trusted_or_higher());
    assert_eq!(initial_trust(Provenance::Agent), TrustLevel::Unverified);
    assert_eq!(initial_trust(Provenance::User), TrustLevel::Trusted);
    assert_eq!(initial_trust(Provenance::System), TrustLevel::System);
}

#[test]
fn promotion_matrix_is_pinned_for_every_actor_and_target() {
    let levels = [
        TrustLevel::Unverified,
        TrustLevel::Trusted,
        TrustLevel::Verified,
        TrustLevel::System,
    ];
    let actors = [TrustActor::Agent, TrustActor::User, TrustActor::Host];
    for from in levels {
        for to in levels {
            for actor in actors {
                for evidence_verified in [false, true] {
                    let expected = to.rank() > from.rank()
                        && match actor {
                            TrustActor::Agent => false,
                            TrustActor::User => to == TrustLevel::Trusted,
                            TrustActor::Host => match to {
                                TrustLevel::Unverified => false,
                                TrustLevel::Trusted => true,
                                TrustLevel::Verified => evidence_verified,
                                TrustLevel::System => true,
                            },
                        };
                    assert_eq!(
                        may_promote(from, to, actor, evidence_verified),
                        expected,
                        "from={from:?} to={to:?} actor={actor:?} evidence={evidence_verified}"
                    );
                }
            }
        }
    }
    // Agent promotion is denied even from the bottom and with evidence.
    for to in levels {
        assert!(!may_promote(
            TrustLevel::Unverified,
            to,
            TrustActor::Agent,
            true
        ));
    }
    // A user cannot verify or grant system trust.
    assert!(!may_promote(
        TrustLevel::Unverified,
        TrustLevel::Verified,
        TrustActor::User,
        true
    ));
    assert!(!may_promote(
        TrustLevel::Unverified,
        TrustLevel::System,
        TrustActor::User,
        false
    ));
}

#[test]
fn store_enforces_the_trust_ladder_and_confirmation() {
    let (_dir, mut store) = open_store();
    let draft = MemoryDraft::new(
        "the cache lives in memory",
        MemoryScope::Global,
        Provenance::Agent,
    );
    let record = store.create(draft, 100).unwrap();
    assert_eq!(record.trust, TrustLevel::Unverified);
    assert_eq!(record.provenance, Provenance::Agent);

    for target in [
        TrustLevel::Trusted,
        TrustLevel::Verified,
        TrustLevel::System,
    ] {
        let error = store
            .promote(&record.id, target, TrustActor::Agent, true, 101)
            .unwrap_err();
        assert!(
            matches!(error, MemoryError::TrustEscalation(_)),
            "{error:?}"
        );
    }
    let error = store
        .promote(
            &record.id,
            TrustLevel::Verified,
            TrustActor::User,
            true,
            101,
        )
        .unwrap_err();
    assert!(matches!(error, MemoryError::TrustEscalation(_)));
    let error = store
        .promote(&record.id, TrustLevel::System, TrustActor::User, false, 101)
        .unwrap_err();
    assert!(matches!(error, MemoryError::TrustEscalation(_)));

    let confirmed = store.confirm_by_user(&record.id, 102).unwrap();
    assert_eq!(confirmed.trust, TrustLevel::Trusted);
    assert_eq!(confirmed.updated_at, 102);
    // Confirming an already trusted record is a no-op.
    let again = store.confirm_by_user(&record.id, 103).unwrap();
    assert_eq!(again.trust, TrustLevel::Trusted);
    assert_eq!(again.updated_at, 102);

    let error = store
        .promote(
            &record.id,
            TrustLevel::Verified,
            TrustActor::Host,
            false,
            104,
        )
        .unwrap_err();
    assert!(matches!(error, MemoryError::TrustEscalation(_)));
    let verified = store
        .promote(
            &record.id,
            TrustLevel::Verified,
            TrustActor::Host,
            true,
            105,
        )
        .unwrap();
    assert_eq!(verified.trust, TrustLevel::Verified);
    let system = store
        .promote(&record.id, TrustLevel::System, TrustActor::Host, false, 106)
        .unwrap();
    assert_eq!(system.trust, TrustLevel::System);
    let error = store
        .promote(&record.id, TrustLevel::Trusted, TrustActor::Host, true, 107)
        .unwrap_err();
    assert!(matches!(error, MemoryError::TrustEscalation(_)));

    let user = store
        .create(
            MemoryDraft::new("user preference", MemoryScope::Global, Provenance::User),
            200,
        )
        .unwrap();
    assert_eq!(user.trust, TrustLevel::Trusted);
    let system = store
        .create(
            MemoryDraft::new("policy fact", MemoryScope::Global, Provenance::System),
            201,
        )
        .unwrap();
    assert_eq!(system.trust, TrustLevel::System);
}

#[test]
fn agent_authored_memories_start_unverified_and_repetition_never_raises() {
    let (_dir, mut store) = open_store();
    let mut ids = Vec::new();
    for attempt in 0..5 {
        let record = store
            .create(
                MemoryDraft::new(
                    format!("the team prefers pnpm (restatement {attempt})"),
                    MemoryScope::Global,
                    Provenance::Agent,
                ),
                10 + attempt,
            )
            .unwrap();
        assert_eq!(record.trust, TrustLevel::Unverified);
        ids.push(record.id);
    }
    // Updating agent content never raises trust.
    let updated = store
        .update_content(&ids[0], "the team prefers pnpm@10", 50)
        .unwrap();
    assert_eq!(updated.trust, TrustLevel::Unverified);

    // Constructing an elevated agent record and inserting it is rejected.
    let mut forged = updated.clone();
    forged.id = "mem_forged".into();
    forged.trust = TrustLevel::Verified;
    let error = store.insert(forged).unwrap_err();
    assert!(
        matches!(error, MemoryError::TrustEscalation(_)),
        "{error:?}"
    );
}
