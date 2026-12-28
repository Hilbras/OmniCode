//! Subagent model pool resolution (spec 0019a): `[secondary_model]` aliases
//! with a `primary` alias and caller-inherit fallback.

use std::collections::BTreeMap;

use omnicode_config::SecondaryModelSection;

/// Concrete provider/model/effort binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelBinding {
    pub provider: String,
    pub model: String,
    pub effort: Option<String>,
}

impl ModelBinding {
    pub fn new(
        provider: impl Into<String>,
        model: impl Into<String>,
        effort: Option<String>,
    ) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
            effort,
        }
    }

    /// Runtime alias `provider/model`.
    pub fn alias(&self) -> String {
        format!("{}/{}", self.provider, self.model)
    }
}

/// Resolved secondary-model pool.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelPool {
    default_model: Option<String>,
    models: BTreeMap<String, omnicode_config::SecondaryModelEntry>,
}

impl ModelPool {
    pub fn from_config(section: &SecondaryModelSection) -> Self {
        Self {
            default_model: section
                .default_model
                .clone()
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty()),
            models: section.models.clone(),
        }
    }

    pub fn default_alias(&self) -> Option<&str> {
        self.default_model.as_deref()
    }

    pub fn aliases(&self) -> Vec<&str> {
        self.models.keys().map(String::as_str).collect()
    }

    /// Resolve the binding for a subagent spawn.
    ///
    /// - `requested == Some("primary")` -> caller binding.
    /// - `requested == Some(alias)` -> named entry (unknown is an error).
    /// - `None` -> configured default alias, else inherit caller.
    pub fn resolve(
        &self,
        requested: Option<&str>,
        primary: &ModelBinding,
    ) -> Result<ModelBinding, String> {
        if let Some(alias) = requested {
            let alias = alias.trim();
            if alias.is_empty() || alias == "primary" {
                return Ok(primary.clone());
            }
            return self.lookup(alias, primary);
        }
        match self.default_model.as_deref() {
            Some("primary") | None => Ok(primary.clone()),
            Some(alias) => self.lookup(alias, primary),
        }
    }

    fn lookup(&self, alias: &str, primary: &ModelBinding) -> Result<ModelBinding, String> {
        let entry = self
            .models
            .get(alias)
            .ok_or_else(|| format!("unknown secondary model '{alias}'"))?;
        if entry.provider.trim().is_empty() || entry.model.trim().is_empty() {
            return Err(format!(
                "secondary model '{alias}' is missing provider or model"
            ));
        }
        Ok(ModelBinding::new(
            entry.provider.trim(),
            entry.model.trim(),
            entry.effort.clone().or_else(|| primary.effort.clone()),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use omnicode_config::SecondaryModelEntry;

    fn section() -> SecondaryModelSection {
        let mut models = BTreeMap::new();
        models.insert(
            "fast".into(),
            SecondaryModelEntry {
                provider: "anthropic".into(),
                model: "claude-haiku".into(),
                effort: Some("low".into()),
            },
        );
        models.insert(
            "deep".into(),
            SecondaryModelEntry {
                provider: "openai".into(),
                model: "gpt-5".into(),
                effort: None,
            },
        );
        SecondaryModelSection {
            default_model: Some("fast".into()),
            models,
        }
    }

    #[test]
    fn resolves_default_primary_named_and_inherit() {
        let pool = ModelPool::from_config(&section());
        let primary = ModelBinding::new("anthropic", "claude-sonnet", Some("high".into()));
        let default = pool.resolve(None, &primary).unwrap();
        assert_eq!(default.provider, "anthropic");
        assert_eq!(default.model, "claude-haiku");
        assert_eq!(default.effort.as_deref(), Some("low"));
        assert_eq!(pool.resolve(Some("primary"), &primary).unwrap(), primary);
        let deep = pool.resolve(Some("deep"), &primary).unwrap();
        assert_eq!(deep.alias(), "openai/gpt-5");
        assert_eq!(
            deep.effort.as_deref(),
            Some("high"),
            "inherits primary effort"
        );
        assert!(pool.resolve(Some("missing"), &primary).is_err());

        let empty = ModelPool::default();
        assert_eq!(empty.resolve(None, &primary).unwrap(), primary);
        assert_eq!(empty.aliases(), Vec::<&str>::new());
    }

    #[test]
    fn missing_default_alias_and_incomplete_entry_error() {
        let mut models = BTreeMap::new();
        models.insert(
            "broken".into(),
            SecondaryModelEntry {
                provider: String::new(),
                model: "m".into(),
                effort: None,
            },
        );
        let pool = ModelPool::from_config(&SecondaryModelSection {
            default_model: Some("nope".into()),
            models,
        });
        let primary = ModelBinding::new("p", "m", None);
        assert!(
            pool.resolve(None, &primary)
                .unwrap_err()
                .contains("unknown secondary model")
        );
        let pool = ModelPool::from_config(&SecondaryModelSection {
            default_model: Some("broken".into()),
            models: {
                let mut m = BTreeMap::new();
                m.insert(
                    "broken".into(),
                    SecondaryModelEntry {
                        provider: String::new(),
                        model: "m".into(),
                        effort: None,
                    },
                );
                m
            },
        });
        assert!(
            pool.resolve(None, &primary)
                .unwrap_err()
                .contains("missing provider")
        );
    }
}
