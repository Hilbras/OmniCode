//! Model context-window lookup from the models.dev catalog (cached locally).
//!
//! The old TUI read `limit.context` from models.dev into `maxContextSize` and
//! fed it to the footer/`/status` context meter. We cache the compact
//! `provider -> model -> context` map in `<home>/cache/models-dev-limits.json`
//! and refresh it in the background at most once a day.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::{Duration, SystemTime};

use omnicode_egress::EgressPolicy;
use serde_json::Value;

/// `provider -> model -> context window (tokens)`.
pub type Limits = BTreeMap<String, BTreeMap<String, u64>>;

const CACHE_FILE: &str = "models-dev-limits.json";
const REFRESH_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

pub fn cache_path(home: &Path) -> std::path::PathBuf {
    home.join("cache").join(CACHE_FILE)
}

/// Extract `provider -> model -> context` from a models.dev `api.json` document.
pub fn extract(value: &Value) -> Limits {
    let mut out: Limits = BTreeMap::new();
    let Some(map) = value.as_object() else {
        return out;
    };
    for (key, entry) in map {
        let Some(obj) = entry.as_object() else {
            continue;
        };
        let provider_id = obj
            .get("id")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(key.as_str())
            .to_string();
        let Some(models) = obj.get("models").and_then(|v| v.as_object()) else {
            continue;
        };
        let mut inner: BTreeMap<String, u64> = BTreeMap::new();
        for (mid, m) in models {
            let Some(m) = m.as_object() else { continue };
            let Some(limit) = m.get("limit").and_then(|v| v.as_object()) else {
                continue;
            };
            let context = limit
                .get("context")
                .and_then(|v| v.as_u64())
                .or_else(|| limit.get("input").and_then(|v| v.as_u64()));
            if let Some(ctx) = context.filter(|c| *c > 0) {
                let id = m
                    .get("id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or(mid.as_str());
                inner.insert(id.to_string(), ctx);
                inner.entry(mid.clone()).or_insert(ctx);
            }
        }
        if !inner.is_empty() {
            out.entry(provider_id).or_default().extend(inner);
        }
    }
    out
}

/// Load the cached limits (missing/corrupt cache → `None`).
pub fn load(home: &Path) -> Option<Limits> {
    let text = std::fs::read_to_string(cache_path(home)).ok()?;
    let value: Value = serde_json::from_str(&text).ok()?;
    let map = value.as_object()?;
    let mut out = Limits::new();
    for (provider, models) in map {
        let Some(models) = models.as_object() else {
            continue;
        };
        let mut inner = BTreeMap::new();
        for (model, ctx) in models {
            if let Some(n) = ctx.as_u64().filter(|n| *n > 0) {
                inner.insert(model.clone(), n);
            }
        }
        if !inner.is_empty() {
            out.insert(provider.clone(), inner);
        }
    }
    Some(out)
}

/// Persist compact limits as `{provider: {model: context}}`.
pub fn save(home: &Path, limits: &Limits) -> std::io::Result<()> {
    let path = cache_path(home);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string(limits).map_err(std::io::Error::other)?;
    std::fs::write(path, json)
}

/// Whether the cache is missing or older than a day.
pub fn needs_refresh(home: &Path) -> bool {
    let path = cache_path(home);
    let Ok(meta) = std::fs::metadata(&path) else {
        return true;
    };
    let Ok(modified) = meta.modified() else {
        return true;
    };
    match SystemTime::now().duration_since(modified) {
        Ok(age) => age > REFRESH_AFTER,
        Err(_) => true,
    }
}

/// Fetch models.dev and write the compact limits cache.
pub fn fetch_and_cache(home: &Path) -> Result<usize, String> {
    let policy = EgressPolicy::strict();
    let client = omnicode_egress::EgressClient::new(policy).map_err(|e| e.to_string())?;
    let headers =
        omnicode_egress::headers(&[("accept", "application/json")]).map_err(|e| e.to_string())?;
    let response = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                let rt = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("runtime build");
                rt.block_on(async {
                    tokio::time::timeout(
                        std::time::Duration::from_secs(30),
                        client.get_json(omnicode_providers::catalog::DEFAULT_CATALOG_URL, &headers),
                    )
                    .await
                })
            })
            .join()
            .expect("runtime thread panicked")
    })
    .map_err(|_| "catalog fetch timed out".to_string())?
    .map_err(|e| e.to_string())?;
    if !response.ok() {
        return Err(format!("catalog fetch failed: HTTP {}", response.status));
    }
    let value: Value = response.json().map_err(|e| e.to_string())?;
    let limits = extract(&value);
    save(home, &limits).map_err(|e| e.to_string())?;
    Ok(limits.values().map(|m| m.len()).sum())
}

/// Resolve the context window for `provider` + `model` from cached limits.
pub fn resolve(limits: &Limits, provider: &str, model: &str) -> Option<u64> {
    let provider = provider.trim();
    let model = model.trim();
    if model.is_empty() {
        return None;
    }
    let exact = |map: &BTreeMap<String, u64>, key: &str| map.get(key).copied();
    // 1. Same provider: exact model key, then model without a `provider/` prefix.
    if let Some(map) = limits.get(provider) {
        if let Some(v) = exact(map, model) {
            return Some(v);
        }
        if let Some(rest) = model
            .strip_prefix(&format!("{provider}/"))
            .or_else(|| model.strip_prefix(&format!("{provider}-")))
            && let Some(v) = exact(map, rest)
        {
            return Some(v);
        }
        // provider-scoped suffix match (e.g. `nemotron-...` vs `nvidia/nemotron-...`)
        if let Some((_, v)) = map
            .iter()
            .find(|(k, _)| k.as_str() == model || k.ends_with(&format!("/{model}")))
        {
            return Some(*v);
        }
    }
    // 2. Any provider: exact model key (gateways often re-list upstream models).
    //    Also strip OpenRouter-style `:free` / `:thinking` suffixes.
    let base_model = model.split(':').next().unwrap_or(model);
    let mut suffix: Option<u64> = None;
    for map in limits.values() {
        if let Some(v) = map.get(model).or_else(|| map.get(base_model)) {
            return Some(*v);
        }
        if suffix.is_none()
            && let Some((_, v)) = map.iter().find(|(k, _)| {
                k.as_str() == base_model
                    || k.ends_with(&format!("/{model}"))
                    || model.ends_with(&format!("/{k}"))
            })
        {
            suffix = Some(*v);
        }
    }
    suffix
}

/// Look up and return the window for a `provider/model` alias.
pub fn window_for_alias(home: &Path, alias: &str) -> Option<u64> {
    let (provider, model) = alias.split_once('/')?;
    let limits = load(home)?;
    resolve(&limits, provider, model)
}

/// Spawn a background refresh of the limits cache when it is missing/stale.
/// Never blocks the UI; the resolved window is picked up on the next turn or
/// model change.
pub fn refresh_in_background(home: &Path) -> bool {
    if !needs_refresh(home) {
        return false;
    }
    let home = home.to_path_buf();
    std::thread::spawn(move || {
        let _ = fetch_and_cache(&home);
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn extracts_limit_context_and_resolves_provider_models() {
        let doc = json!({
            "nvidia": {
                "id": "nvidia",
                "models": {
                    "nvidia/nemotron-3.5-super-vl-120b-a12b": {
                        "id": "nvidia/nemotron-3.5-super-vl-120b-a12b",
                        "limit": {"context": 1048576, "output": 131072}
                    }
                }
            },
            "anthropic": {
                "id": "anthropic",
                "models": {
                    "claude-sonnet-4-5": {"limit": {"input": 200000}}
                }
            }
        });
        let limits = extract(&doc);
        assert_eq!(
            resolve(&limits, "nvidia", "nvidia/nemotron-3.5-super-vl-120b-a12b"),
            Some(1_048_576)
        );
        // bare model name also resolves via the provider-scoped suffix match
        assert_eq!(
            resolve(&limits, "nvidia", "nemotron-3.5-super-vl-120b-a12b"),
            Some(1_048_576)
        );
        // input limit used when context is absent
        assert_eq!(
            resolve(&limits, "anthropic", "claude-sonnet-4-5"),
            Some(200_000)
        );
        assert_eq!(resolve(&limits, "nope", "missing"), None);
    }

    #[test]
    fn cache_roundtrip_and_stale_check() {
        let dir = tempfile::tempdir().unwrap();
        assert!(needs_refresh(dir.path()));
        let mut limits = Limits::new();
        limits.insert(
            "p".into(),
            [("m".to_string(), 1000u64)].into_iter().collect(),
        );
        save(dir.path(), &limits).unwrap();
        assert!(!needs_refresh(dir.path()));
        let loaded = load(dir.path()).unwrap();
        assert_eq!(resolve(&loaded, "p", "m"), Some(1000));
    }
}
