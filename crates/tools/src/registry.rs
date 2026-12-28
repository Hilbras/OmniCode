//! Tool registry: canonical + normalized names, aliases, scoped overlay
//! layers, per-request snapshots and `execute.after` hooks (spec 0021d).

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::Value;

use crate::contract::{Tool, ToolMeta};
use crate::execution::AfterToolHook;

/// Reserved tool name for the CodeMode `execute` entry point.
pub const RESERVED_TOOL_NAME: &str = "execute";

/// Normalize a tool name to identifier-safe form: characters outside
/// `[A-Za-z0-9_]` become `_` (whitespace trimmed; existing underscores kept).
pub fn normalize_tool_name(raw: &str) -> String {
    let trimmed = raw.trim();
    let mapped: String = trimmed
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if mapped.is_empty() {
        "tool".to_string()
    } else {
        mapped
    }
}

/// Whether a (normalized) name is reserved (`execute`).
pub fn is_reserved_tool_name(raw: &str) -> bool {
    normalize_tool_name(raw).eq_ignore_ascii_case(RESERVED_TOOL_NAME)
}

/// A registered tool captured at registration time (meta clone is immutable
/// even if the tool's internal metadata changes later).
#[derive(Clone)]
pub struct Entry {
    pub tool: Arc<dyn Tool>,
    pub meta: ToolMeta,
}

#[derive(Clone, Default)]
struct Layer {
    tools: BTreeMap<String, Entry>,
    aliases: BTreeMap<String, String>,
    after_hooks: Vec<AfterToolHook>,
}

/// Registry of effective tools layered as a scoped overlay stack.
#[derive(Clone)]
pub struct Registry {
    layers: Vec<Layer>,
}

impl Default for Registry {
    fn default() -> Self {
        Self {
            layers: vec![Layer::default()],
        }
    }
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    fn top_mut(&mut self) -> &mut Layer {
        self.layers
            .last_mut()
            .expect("registry always has a base layer")
    }

    /// Register a tool in the current (top) layer. Names are normalized and
    /// `execute` is reserved (returns `None`, registration ignored).
    pub fn register(&mut self, tool: Arc<dyn Tool>) -> Option<Entry> {
        let mut meta = tool.meta().clone();
        let raw_name = meta.name.clone();
        let name = normalize_tool_name(&raw_name);
        if is_reserved_tool_name(&name) {
            return None;
        }
        meta.name = name.clone();
        let normalized_aliases: Vec<String> = meta
            .aliases
            .iter()
            .map(|alias| normalize_tool_name(alias))
            .filter(|alias| !is_reserved_tool_name(alias) && alias != &name)
            .collect();
        meta.aliases = normalized_aliases.clone();
        let entry = Entry { tool, meta };
        let layer = self.top_mut();
        let old = layer.tools.insert(name.clone(), entry);
        if raw_name != name && !is_reserved_tool_name(&raw_name) {
            layer.aliases.insert(raw_name, name.clone());
        }
        for alias in normalized_aliases {
            layer.aliases.insert(alias, name.clone());
        }
        old
    }

    /// Register an explicit alias for a resolvable canonical name in the
    /// current layer. Returns false when unknown, taken, or reserved.
    pub fn alias(&mut self, alias: &str, canonical: &str) -> bool {
        let alias = normalize_tool_name(alias);
        if is_reserved_tool_name(&alias) || self.resolve(&alias).is_some() {
            return false;
        }
        let Some(entry) = self.resolve(canonical) else {
            return false;
        };
        let canonical = entry.meta.name.clone();
        self.top_mut().aliases.insert(alias, canonical);
        true
    }

    fn lookup_in_layer<'a>(&'a self, idx: usize, key: &str) -> Option<&'a Entry> {
        let layer = &self.layers[idx];
        if let Some(entry) = layer.tools.get(key) {
            return Some(entry);
        }
        if let Some((_, entry)) = layer
            .tools
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(key))
        {
            return Some(entry);
        }
        let canonical = layer
            .aliases
            .get(key)
            .or_else(|| {
                layer
                    .aliases
                    .iter()
                    .find(|(alias, _)| alias.eq_ignore_ascii_case(key))
                    .map(|(_, canonical)| canonical)
            })?
            .clone();
        for lower in (0..=idx).rev() {
            if let Some(entry) = self.layers[lower].tools.get(&canonical) {
                return Some(entry);
            }
        }
        None
    }

    /// Resolve a name or alias; later overlay layers win, closing reveals prior.
    pub fn resolve(&self, name: &str) -> Option<&Entry> {
        let normalized = normalize_tool_name(name);
        let lower = normalized.to_ascii_lowercase();
        for key in [name, normalized.as_str(), lower.as_str()] {
            for idx in (0..self.layers.len()).rev() {
                if let Some(entry) = self.lookup_in_layer(idx, key) {
                    return Some(entry);
                }
            }
        }
        None
    }

    fn effective(&self) -> BTreeMap<&str, &Entry> {
        let mut map = BTreeMap::new();
        for layer in &self.layers {
            for (name, entry) in &layer.tools {
                map.insert(name.as_str(), entry);
            }
        }
        map
    }

    pub fn list(&self) -> Vec<&Entry> {
        self.effective().into_values().collect()
    }

    pub fn names(&self) -> Vec<&str> {
        self.effective().into_keys().collect()
    }

    pub fn len(&self) -> usize {
        self.effective().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Remove the effective (topmost) registration of `name`.
    pub fn remove(&mut self, name: &str) -> Option<Entry> {
        let key = normalize_tool_name(name);
        for idx in (0..self.layers.len()).rev() {
            if let Some(entry) = self.layers[idx].tools.remove(&key) {
                self.layers[idx].aliases.retain(|_, canon| canon != &key);
                return Some(entry);
            }
        }
        None
    }

    /// Push a new empty overlay layer; returns the new depth (base = 0).
    pub fn push_overlay(&mut self) -> usize {
        self.layers.push(Layer::default());
        self.layers.len() - 1
    }

    /// Close the top overlay layer (the base layer cannot be closed).
    pub fn pop_overlay(&mut self) -> bool {
        if self.layers.len() > 1 {
            self.layers.pop();
            true
        } else {
            false
        }
    }

    pub fn overlay_depth(&self) -> usize {
        self.layers.len() - 1
    }

    /// Run `f` with a scoped overlay; the overlay closes on return.
    pub fn with_overlay<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        self.push_overlay();
        let result = f(self);
        self.pop_overlay();
        result
    }

    /// Register an `execute.after` hook in the current layer.
    pub fn register_after_hook(&mut self, hook: AfterToolHook) {
        self.top_mut().after_hooks.push(hook);
    }

    /// Effective after-hooks in registration order (base → top).
    pub fn after_hooks(&self) -> Vec<AfterToolHook> {
        self.layers
            .iter()
            .flat_map(|layer| layer.after_hooks.iter().cloned())
            .collect()
    }

    /// Frozen copy of the current effective registry (per-request capture).
    pub fn snapshot(&self) -> Registry {
        self.clone()
    }

    /// Provider-shaped tool definitions: `[{name, description, parameters}]`.
    pub fn provider_schema(&self) -> Value {
        let mut tools = Vec::new();
        for e in self.list() {
            tools.push(serde_json::json!({
                "name": e.meta.name,
                "description": e.meta.description,
                "parameters": e.meta.parameters,
            }));
        }
        Value::Array(tools)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contract::{ToolContext, ToolResult};
    use async_trait::async_trait;

    struct Named {
        meta: ToolMeta,
    }
    #[async_trait]
    impl Tool for Named {
        fn meta(&self) -> &ToolMeta {
            &self.meta
        }
        async fn execute(&self, _args: Value, _ctx: &ToolContext) -> ToolResult {
            ToolResult::ok(self.meta.name.clone())
        }
    }
    fn tool(name: &str) -> Arc<Named> {
        let mut meta = ToolMeta::new(name, "desc", serde_json::json!({"type": "object"}));
        meta.aliases = vec![format!("{name}_alias")];
        Arc::new(Named { meta })
    }

    #[test]
    fn normalizes_names_reserves_execute_and_resolves_aliases() {
        assert_eq!(normalize_tool_name("  my-tool.v2  "), "my_tool_v2");
        assert_eq!(normalize_tool_name("a--b"), "a__b");
        assert_eq!(normalize_tool_name("mcp__fake__echo"), "mcp__fake__echo");
        assert_eq!(normalize_tool_name("  "), "tool");
        assert!(is_reserved_tool_name("execute"));
        assert!(is_reserved_tool_name("EXECUTE"));
        let mut r = Registry::new();
        assert!(r.register(tool("execute")).is_none());
        assert!(r.register(tool("my-tool.v2")).is_none());
        assert!(r.resolve("my-tool.v2").is_some());
        assert!(r.resolve("my_tool_v2").is_some());
        assert!(r.resolve("my-tool.v2").is_some());
        assert!(r.resolve("my_tool_v2_alias").is_some());
        assert!(r.resolve("execute").is_none());
    }

    #[test]
    fn overlays_shadow_reveal_and_snapshot_captures_effective_tools() {
        let mut r = Registry::new();
        r.register(tool("Echo"));
        r.register_after_hook(Arc::new(|_info, result| result));
        let base_snapshot = r.snapshot();
        let depth = r.push_overlay();
        assert_eq!(depth, 1);
        r.register(tool("Echo"));
        r.register(tool("OnlyOverlay"));
        assert_eq!(r.resolve("OnlyOverlay").unwrap().meta.name, "OnlyOverlay");
        assert_eq!(r.len(), 2);
        assert!(base_snapshot.resolve("OnlyOverlay").is_none());
        assert_eq!(base_snapshot.len(), 1);
        assert_eq!(base_snapshot.after_hooks().len(), 1);
        assert_eq!(r.after_hooks().len(), 1);
        let inner_snapshot = r.snapshot();
        assert!(r.pop_overlay());
        assert!(r.resolve("OnlyOverlay").is_none());
        assert!(inner_snapshot.resolve("OnlyOverlay").is_some());
        assert!(!r.pop_overlay());
        let scoped = r.with_overlay(|reg| {
            reg.register(tool("Scoped"));
            reg.resolve("Scoped").is_some()
        });
        assert!(scoped);
        assert!(r.resolve("Scoped").is_none());
    }

    #[test]
    fn resolves_canonical_alias_and_unknown_with_case_fallback() {
        let mut r = Registry::new();
        r.register(tool("Echo"));
        assert_eq!(r.len(), 1);
        assert!(r.resolve("Echo").is_some());
        assert!(r.resolve("echo").is_some());
        assert!(r.resolve("nope").is_none());
        assert!(!r.alias("e", "missing"));
        assert!(r.alias("e2", "Echo"));
        assert!(r.resolve("e2").is_some());
        assert!(!r.alias("execute", "Echo"));
        let schema = r.provider_schema();
        assert_eq!(schema[0]["name"], "Echo");
    }
}
