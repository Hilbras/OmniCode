//! Context-length cache (spec 0045b): `<home>/cache/context-lengths.json`
//! with provenance-preserving atomic writes.
//!
//! Resolution precedence: explicit config override > explicit cache entry >
//! provider-confirmed entry (with provenance) > static table (models.dev
//! cache, then built-in table). Failed provider probes enter a 5-minute
//! cooldown before another probe is attempted.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Failed provider probes are skipped for 5 minutes.
pub const PROBE_COOLDOWN_MS: i64 = 5 * 60 * 1000;
/// Cache file name under `<home>/cache/`.
pub const CONTEXT_LENGTHS_FILE: &str = "context-lengths.json";

/// Where a context length came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContextLengthSource {
    Explicit,
    Provider,
    Static,
}

/// One cached context-length entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ContextLengthEntry {
    pub tokens: u64,
    pub source: ContextLengthSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provenance: Option<String>,
    #[serde(default)]
    pub updated_at_ms: i64,
}

/// Resolved context-length value.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedContextLength {
    pub tokens: u64,
    pub source: ContextLengthSource,
    pub provenance: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct ProbeFailure {
    failed_at_ms: i64,
    error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CacheFile {
    #[serde(default = "cache_version")]
    version: u32,
    #[serde(default)]
    entries: BTreeMap<String, ContextLengthEntry>,
    #[serde(default)]
    probes: BTreeMap<String, ProbeFailure>,
}

fn cache_version() -> u32 {
    1
}

impl Default for CacheFile {
    fn default() -> Self {
        Self {
            version: cache_version(),
            entries: BTreeMap::new(),
            probes: BTreeMap::new(),
        }
    }
}

/// Outcome of a provider probe attempt.
#[derive(Debug, Clone, PartialEq)]
pub enum ProbeOutcome {
    Confirmed(ResolvedContextLength),
    Failed { error: String },
    Cooldown { remaining_ms: i64 },
}

/// Path of the context-length cache file.
pub fn cache_path(home: &Path) -> PathBuf {
    home.join("cache").join(CONTEXT_LENGTHS_FILE)
}

fn normalize_alias(alias: &str) -> String {
    alias.trim().to_string()
}

fn load_cache(home: &Path) -> CacheFile {
    let Ok(text) = std::fs::read_to_string(cache_path(home)) else {
        return CacheFile::default();
    };
    serde_json::from_str::<CacheFile>(&text).unwrap_or_default()
}

fn save_cache_atomic(home: &Path, cache: &CacheFile) -> std::io::Result<()> {
    let path = cache_path(home);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension(format!("json.tmp-{}", std::process::id()));
    let json = serde_json::to_string_pretty(cache).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, json)?;
    if let Err(err) = std::fs::rename(&tmp, &path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

/// Load cached entries.
pub fn load_entries(home: &Path) -> BTreeMap<String, ContextLengthEntry> {
    load_cache(home).entries
}

/// Set/replace an explicit override entry (highest cache precedence).
pub fn set_explicit_override(
    home: &Path,
    alias: &str,
    tokens: u64,
    now_ms: i64,
) -> std::io::Result<()> {
    let mut cache = load_cache(home);
    cache.entries.insert(
        normalize_alias(alias),
        ContextLengthEntry {
            tokens,
            source: ContextLengthSource::Explicit,
            provenance: Some("explicit".into()),
            updated_at_ms: now_ms,
        },
    );
    save_cache_atomic(home, &cache)
}

/// Record a provider-confirmed context length. Explicit entries are preserved
/// (never overwritten); other entries/provenance stay intact.
pub fn record_provider_confirmed(
    home: &Path,
    alias: &str,
    tokens: u64,
    provenance: &str,
    now_ms: i64,
) -> std::io::Result<()> {
    if tokens == 0 {
        return Ok(());
    }
    let key = normalize_alias(alias);
    let mut cache = load_cache(home);
    if let Some(existing) = cache.entries.get(&key)
        && existing.source == ContextLengthSource::Explicit
    {
        return Ok(());
    }
    cache.entries.insert(
        key.clone(),
        ContextLengthEntry {
            tokens,
            source: ContextLengthSource::Provider,
            provenance: (!provenance.trim().is_empty()).then(|| provenance.trim().to_string()),
            updated_at_ms: now_ms,
        },
    );
    cache.probes.remove(&key);
    save_cache_atomic(home, &cache)
}

/// Remove one cache entry.
pub fn clear_entry(home: &Path, alias: &str) -> std::io::Result<()> {
    let mut cache = load_cache(home);
    cache.entries.remove(&normalize_alias(alias));
    save_cache_atomic(home, &cache)
}

/// Remaining probe cooldown for `alias` at `now_ms`, if a recent failure is recorded.
pub fn probe_cooldown_remaining_ms(home: &Path, alias: &str, now_ms: i64) -> Option<i64> {
    let cache = load_cache(home);
    let failure = cache.probes.get(&normalize_alias(alias))?;
    let elapsed = now_ms.saturating_sub(failure.failed_at_ms);
    (elapsed < PROBE_COOLDOWN_MS).then_some(PROBE_COOLDOWN_MS - elapsed)
}

/// Probe context length with a 5-minute failure cooldown. The closure is not
/// called while a cooldown is active.
pub fn probe_with<F>(home: &Path, alias: &str, now_ms: i64, probe: F) -> ProbeOutcome
where
    F: FnOnce() -> Result<u64, String>,
{
    let key = normalize_alias(alias);
    let mut cache = load_cache(home);
    if let Some(failure) = cache.probes.get(&key) {
        let elapsed = now_ms.saturating_sub(failure.failed_at_ms);
        if elapsed < PROBE_COOLDOWN_MS {
            return ProbeOutcome::Cooldown {
                remaining_ms: PROBE_COOLDOWN_MS - elapsed,
            };
        }
    }
    match probe() {
        Ok(tokens) if tokens > 0 => {
            if let Some(existing) = cache.entries.get(&key)
                && existing.source == ContextLengthSource::Explicit
            {
                let entry = existing.clone();
                cache.probes.remove(&key);
                let _ = save_cache_atomic(home, &cache);
                return ProbeOutcome::Confirmed(ResolvedContextLength {
                    tokens: entry.tokens,
                    source: entry.source,
                    provenance: entry.provenance,
                });
            }
            let entry = ContextLengthEntry {
                tokens,
                source: ContextLengthSource::Provider,
                provenance: Some("provider:probe".into()),
                updated_at_ms: now_ms,
            };
            cache.entries.insert(key.clone(), entry.clone());
            cache.probes.remove(&key);
            let _ = save_cache_atomic(home, &cache);
            ProbeOutcome::Confirmed(ResolvedContextLength {
                tokens: entry.tokens,
                source: entry.source,
                provenance: entry.provenance,
            })
        }
        Ok(_) => fail_probe(home, key, now_ms, "probe returned 0 tokens"),
        Err(error) => fail_probe(home, key, now_ms, &error),
    }
}

fn fail_probe(home: &Path, key: String, now_ms: i64, error: &str) -> ProbeOutcome {
    let mut cache = load_cache(home);
    let message = error.chars().take(500).collect::<String>();
    cache.probes.insert(
        key,
        ProbeFailure {
            failed_at_ms: now_ms,
            error: message.clone(),
        },
    );
    let _ = save_cache_atomic(home, &cache);
    ProbeOutcome::Failed { error: message }
}

fn builtin_static(model: &str) -> Option<(u64, &'static str)> {
    let lower = model.to_ascii_lowercase();
    let table: &[(&str, u64)] = &[
        ("claude-sonnet-4", 200_000),
        ("claude-opus-4", 200_000),
        ("gpt-4.1", 1_000_000),
        ("gpt-4o", 128_000),
        ("gemini-2.5", 1_000_000),
        ("gemini-2.0", 1_000_000),
    ];
    table
        .iter()
        .find(|(needle, _)| lower.contains(needle))
        .map(|(needle, tokens)| (*tokens, *needle))
}

/// Resolve the context window for `alias` (`provider/model` or plain model),
/// applying explicit override first.
pub fn resolve_for_alias_with_override(
    home: &Path,
    alias: &str,
    explicit_override: u64,
) -> Option<ResolvedContextLength> {
    if explicit_override > 0 {
        return Some(ResolvedContextLength {
            tokens: explicit_override,
            source: ContextLengthSource::Explicit,
            provenance: Some("config".into()),
        });
    }
    let key = normalize_alias(alias);
    if key.is_empty() {
        return None;
    }
    let cache = load_cache(home);
    if let Some(entry) = cache.entries.get(&key)
        && entry.tokens > 0
    {
        return Some(ResolvedContextLength {
            tokens: entry.tokens,
            source: entry.source,
            provenance: entry.provenance.clone(),
        });
    }
    if key.contains('/')
        && let Some(tokens) = crate::compaction_env::model_window_for_alias(home, &key)
    {
        return Some(ResolvedContextLength {
            tokens,
            source: ContextLengthSource::Static,
            provenance: Some("models.dev".into()),
        });
    }
    let model = key.split_once('/').map(|(_, model)| model).unwrap_or(&key);
    builtin_static(model).map(|(tokens, needle)| ResolvedContextLength {
        tokens,
        source: ContextLengthSource::Static,
        provenance: Some(format!("static:{needle}")),
    })
}

/// Resolve the context window for `alias` without a config override.
pub fn resolve_for_alias(home: &Path, alias: &str) -> Option<ResolvedContextLength> {
    resolve_for_alias_with_override(home, alias, 0)
}
