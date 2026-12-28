//! `[plugins]` configuration: enable/disable installed plugins.
//!
//! `enabled` is an allow-list when non-empty; `disabled` always wins.
//! Installed plugin records live in `<home>/plugins/installed.json`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct PluginsSection {
    /// When non-empty, only these plugin ids are enabled.
    pub enabled: Vec<String>,
    /// Plugin ids that are always disabled.
    pub disabled: Vec<String>,
}

impl PluginsSection {
    pub fn is_empty(&self) -> bool {
        self.enabled.is_empty() && self.disabled.is_empty()
    }

    /// Incremental layer merge: non-empty lists replace the layer below.
    pub fn merge_from(&mut self, other: &PluginsSection) {
        if !other.enabled.is_empty() {
            self.enabled = other.enabled.clone();
        }
        if !other.disabled.is_empty() {
            self.disabled = other.disabled.clone();
        }
    }

    /// Whether a plugin id is enabled given its installed state.
    pub fn allows(&self, id: &str, installed_enabled: bool) -> bool {
        if self.disabled.iter().any(|d| d == id) {
            return false;
        }
        if !self.enabled.is_empty() {
            return self.enabled.iter().any(|e| e == id);
        }
        installed_enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_merges() {
        let section: PluginsSection =
            toml::from_str("enabled = [\"a\"]\ndisabled = [\"b\"]\n").unwrap();
        assert!(section.allows("a", false));
        assert!(!section.allows("b", true));
        assert!(!section.allows("c", true));
        let empty = PluginsSection::default();
        assert!(empty.allows("c", true));
        assert!(!empty.allows("c", false));
        let mut merged = section.clone();
        merged.merge_from(&PluginsSection {
            enabled: vec!["x".into()],
            disabled: vec![],
        });
        assert_eq!(merged.enabled, vec!["x"]);
        assert_eq!(merged.disabled, vec!["b"]);
        assert!(toml::from_str::<PluginsSection>("bogus = 1\n").is_err());
    }
}
