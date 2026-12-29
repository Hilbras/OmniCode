//! Context-length cache tests (spec 0045b): precedence, provenance-preserving
//! atomic writes, and failed-probe 5-minute cooldown.

use std::sync::atomic::{AtomicUsize, Ordering};

use omnicode_sdk::context_lengths::{
    ContextLengthSource, PROBE_COOLDOWN_MS, ProbeOutcome, cache_path, probe_with,
    record_provider_confirmed, resolve_for_alias, resolve_for_alias_with_override,
    set_explicit_override,
};

#[test]
fn explicit_override_beats_provider_and_static_table() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let now = 1_000_000i64;
    // Built-in static table fallback.
    let static_hit = resolve_for_alias(home, "anthropic/claude-sonnet-4-5").unwrap();
    assert_eq!(static_hit.source, ContextLengthSource::Static);
    assert_eq!(static_hit.tokens, 200_000);
    // models.dev cache static table.
    let cache_dir = home.join("cache");
    std::fs::create_dir_all(&cache_dir).unwrap();
    std::fs::write(
        cache_dir.join("models-dev-limits.json"),
        serde_json::json!({"local": {"test-model": 64_000}}).to_string(),
    )
    .unwrap();
    let models_dev = resolve_for_alias(home, "local/test-model").unwrap();
    assert_eq!(models_dev.source, ContextLengthSource::Static);
    assert_eq!(models_dev.tokens, 64_000);
    assert_eq!(models_dev.provenance.as_deref(), Some("models.dev"));

    // Provider-confirmed entry outranks the static table.
    record_provider_confirmed(home, "local/test-model", 128_000, "probe", now).unwrap();
    let provider = resolve_for_alias(home, "local/test-model").unwrap();
    assert_eq!(provider.source, ContextLengthSource::Provider);
    assert_eq!(provider.tokens, 128_000);
    assert_eq!(provider.provenance.as_deref(), Some("probe"));

    // Explicit cache entry outranks provider-confirmed.
    set_explicit_override(home, "local/test-model", 256_000, now).unwrap();
    let explicit = resolve_for_alias(home, "local/test-model").unwrap();
    assert_eq!(explicit.source, ContextLengthSource::Explicit);
    assert_eq!(explicit.tokens, 256_000);
    // Config override outranks every cached value.
    let config_override =
        resolve_for_alias_with_override(home, "local/test-model", 512_000).unwrap();
    assert_eq!(config_override.source, ContextLengthSource::Explicit);
    assert_eq!(config_override.tokens, 512_000);
    assert_eq!(config_override.provenance.as_deref(), Some("config"));
    // Unknown alias falls back to None.
    assert!(resolve_for_alias(home, "unknown/model").is_none());
}

#[test]
fn provider_writes_preserve_explicit_and_other_entries_provenance() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let now = 5_000i64;
    set_explicit_override(home, "local/explicit", 111_111, now).unwrap();
    record_provider_confirmed(home, "local/provider", 222_222, "probe-a", now + 1).unwrap();
    record_provider_confirmed(home, "local/provider", 333_333, "probe-b", now + 2).unwrap();
    // Explicit override is never downgraded/overwritten by provider refresh.
    record_provider_confirmed(home, "local/explicit", 999_999, "probe-c", now + 3).unwrap();
    record_provider_confirmed(home, "local/other", 444_444, "probe-d", now + 4).unwrap();

    let explicit = resolve_for_alias(home, "local/explicit").unwrap();
    assert_eq!(explicit.tokens, 111_111);
    assert_eq!(explicit.source, ContextLengthSource::Explicit);
    let provider = resolve_for_alias(home, "local/provider").unwrap();
    assert_eq!(provider.tokens, 333_333);
    assert_eq!(provider.provenance.as_deref(), Some("probe-b"));
    let other = resolve_for_alias(home, "local/other").unwrap();
    assert_eq!(other.tokens, 444_444);

    // Atomic write leaves a valid JSON cache and no temporary files.
    let path = cache_path(home);
    let text = std::fs::read_to_string(&path).unwrap();
    let doc: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(doc["version"], 1);
    assert_eq!(doc["entries"]["local/explicit"]["tokens"], 111_111);
    let leftovers: Vec<String> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.contains(".tmp-"))
        .collect();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn failed_probe_records_five_minute_cooldown_then_confirms() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let now = 10_000_000i64;
    let calls = AtomicUsize::new(0);
    let first = probe_with(home, "local/test-model", now, || {
        calls.fetch_add(1, Ordering::SeqCst);
        Err("probe timeout".into())
    });
    assert!(matches!(first, ProbeOutcome::Failed { .. }));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    // Within 5 minutes the closure is not called again.
    let second = probe_with(home, "local/test-model", now + 60_000, || {
        calls.fetch_add(1, Ordering::SeqCst);
        Ok(999_999)
    });
    match second {
        ProbeOutcome::Cooldown { remaining_ms } => {
            assert_eq!(remaining_ms, PROBE_COOLDOWN_MS - 60_000);
        }
        other => panic!("expected cooldown, got {other:?}"),
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    // After the cooldown the probe runs and records provenance.
    let third = probe_with(home, "local/test-model", now + PROBE_COOLDOWN_MS, || {
        calls.fetch_add(1, Ordering::SeqCst);
        Ok(123_456)
    });
    match third {
        ProbeOutcome::Confirmed(resolved) => {
            assert_eq!(resolved.tokens, 123_456);
            assert_eq!(resolved.source, ContextLengthSource::Provider);
            assert_eq!(resolved.provenance.as_deref(), Some("provider:probe"));
        }
        other => panic!("expected confirmed, got {other:?}"),
    }
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    let resolved = resolve_for_alias(home, "local/test-model").unwrap();
    assert_eq!(resolved.tokens, 123_456);
    assert_eq!(resolved.source, ContextLengthSource::Provider);
}
