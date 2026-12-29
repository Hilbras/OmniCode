//! Credential pool unit tests: rotation, cooldowns, backoff, snapshots/redaction.

use omnicode_providers::RetryClass;
use omnicode_providers::credential_pool::{
    CredentialPool, DEFAULT_SERVER_COOLDOWN_MS, PoolPolicy, Selection, key_id,
};

fn keys(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| value.to_string()).collect()
}

#[test]
fn rotates_to_next_healthy_key_and_cools_failed_key() {
    let pool = CredentialPool::new(PoolPolicy::default());
    pool.sync_keys("p@u", &keys(&["k1", "k2"]));
    let first = match pool.select_for("p@u", "title", 1_000) {
        Selection::Key(key) => key,
        other => panic!("{other:?}"),
    };
    assert_eq!(first.key(), "k1");
    assert_eq!(first.index, 0);
    // Debug/JSON snapshots must never print key material.
    assert!(!format!("{first:?}").contains("k1"));
    let cooldown = pool.record_failure("p@u", &first.id, RetryClass::RateLimit, Some(2_000), 1_000);
    assert_eq!(cooldown, 2_000);
    assert_eq!(pool.available_count("p@u", 1_000), 1);
    let second = match pool.select_for("p@u", "compression", 1_000) {
        Selection::Key(key) => key,
        other => panic!("{other:?}"),
    };
    assert_eq!(second.key(), "k2");
    assert_eq!(second.index, 1);
    let snapshot = pool.snapshot("p@u", 1_000);
    assert_eq!(snapshot.keys.len(), 2);
    assert!(!snapshot.keys[0].available);
    assert!(snapshot.keys[1].available);
    assert!(snapshot.keys[0].cooldown_remaining_ms > 0);
    let debug = format!("{snapshot:?}");
    assert!(!debug.contains("k1") && !debug.contains("k2"), "{debug}");
}

#[test]
fn cooldown_expires_and_success_clears_failures() {
    let pool = CredentialPool::new(PoolPolicy::default());
    pool.sync_keys("p@u", &keys(&["k1", "k2"]));
    let key = match pool.select_for("p@u", "main", 10) {
        Selection::Key(key) => key,
        other => panic!("{other:?}"),
    };
    pool.record_failure("p@u", &key.id, RetryClass::ProviderInternal, None, 10);
    assert_eq!(pool.available_count("p@u", 10), 1);
    assert_eq!(
        pool.record_failure("p@u", &key.id, RetryClass::ProviderInternal, None, 10),
        DEFAULT_SERVER_COOLDOWN_MS
    );
    match pool.select_for("p@u", "main", 10) {
        Selection::Key(key) => assert_eq!(key.index, 1),
        other => panic!("{other:?}"),
    }
    // After the cooldown expires the first key is selectable again.
    match pool.select_for("p@u", "main", 10 + DEFAULT_SERVER_COOLDOWN_MS) {
        Selection::Key(key) => assert_eq!(key.index, 0),
        other => panic!("{other:?}"),
    }
    pool.record_success("p@u", &key.id, 20_000);
    let snapshot = pool.snapshot("p@u", 20_000);
    assert_eq!(snapshot.keys[0].failures, 0);
    assert!(snapshot.keys[0].available);
}

#[test]
fn exhausted_and_unknown_scopes_are_distinct() {
    let pool = CredentialPool::new(PoolPolicy::default());
    assert_eq!(pool.select_for("missing@u", "main", 1), Selection::NoKeys);
    pool.sync_keys("p@u", &keys(&["k1"]));
    let key = match pool.select_for("p@u", "main", 100) {
        Selection::Key(key) => key,
        other => panic!("{other:?}"),
    };
    pool.record_failure("p@u", &key.id, RetryClass::RateLimit, Some(250), 100);
    matches!(
        pool.select_for("p@u", "main", 100),
        Selection::Exhausted {
            retry_after_ms: Some(250)
        }
    );
    // 250ms declared retry is below the 30s default cooldown; both are
    // represented by the larger cooldown window.
    assert!(pool.min_cooldown_remaining("p@u", 100).is_some());
}

#[test]
fn backoff_is_exponential_capped_and_respects_retry_after() {
    let policy = PoolPolicy {
        retry_after_cap_ms: 5_000,
        rate_limit_backoff_base_ms: 500,
        rate_limit_backoff_max_ms: 2_000,
        ..Default::default()
    };
    assert_eq!(policy.rate_limit_wait_ms(None, 1), Some(500));
    assert_eq!(policy.rate_limit_wait_ms(None, 2), Some(1_000));
    assert_eq!(policy.rate_limit_wait_ms(None, 3), Some(2_000));
    assert_eq!(policy.rate_limit_wait_ms(None, 9), Some(2_000));
    assert_eq!(policy.rate_limit_wait_ms(Some(120), 1), Some(120));
    assert_eq!(policy.rate_limit_wait_ms(Some(9_000), 1), None);
}

#[test]
fn key_ids_are_stable_and_redacted() {
    let id = key_id("p@u", "sk-secret");
    assert_eq!(id, key_id("p@u", "sk-secret"));
    assert!(!id.contains("sk-secret"));
    assert_ne!(id, key_id("p@u", "sk-other"));
}
