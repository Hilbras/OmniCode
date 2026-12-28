//! `[secondary_model]` configuration: named provider/model/effort bindings
//! for subagents (quick/cheap models) with a `"primary"` alias.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SecondaryModelEntry {
    pub provider: String,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SecondaryModelSection {
    /// Default alias used when a subagent does not request a model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_model: Option<String>,
    /// Named model bindings (`provider`/`model`/optional `effort`).
    pub models: BTreeMap<String, SecondaryModelEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_models_and_default_and_rejects_unknown_fields() {
        let section: SecondaryModelSection = toml::from_str(
            r#"
default_model = "fast"
[models.fast]
provider = "anthropic"
model = "claude-haiku"
effort = "low"
[models.deep]
provider = "openai"
model = "gpt-5"
"#,
        )
        .unwrap();
        assert_eq!(section.default_model.as_deref(), Some("fast"));
        assert_eq!(section.models["fast"].provider, "anthropic");
        assert_eq!(section.models["fast"].effort.as_deref(), Some("low"));
        assert_eq!(section.models["deep"].effort, None);
        assert!(toml::from_str::<SecondaryModelSection>("bogus = true\n").is_err());
    }
}
