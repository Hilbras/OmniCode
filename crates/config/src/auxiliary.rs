//! `[auxiliary.<task>]` configuration (spec 0046a): per-task route pins for
//! auxiliary model calls (compression, title, search summary, vision, curator,
//! memory consolidation). Each block accepts only `provider`, `model`,
//! `base_url` and `effort`; omitted fields follow the main model.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// One `[auxiliary.<task>]` block.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AuxiliaryTaskConfig {
    /// Provider id (`auto` / blank follows the main provider).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    /// Model id (blank follows the main model).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Optional endpoint override (uses the provider's auth/key settings).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// Optional reasoning effort override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<String>,
}

impl AuxiliaryTaskConfig {
    /// Whether every field is unset (used to omit empty tables when writing).
    pub fn is_empty(&self) -> bool {
        self.provider.is_none()
            && self.model.is_none()
            && self.base_url.is_none()
            && self.effort.is_none()
    }

    /// Overlay a higher-precedence layer: set fields win (including blank or
    /// `auto` placeholders that reset a lower layer's pin).
    pub fn merge_from(&mut self, other: &Self) {
        if other.provider.is_some() {
            self.provider = other.provider.clone();
        }
        if other.model.is_some() {
            self.model = other.model.clone();
        }
        if other.base_url.is_some() {
            self.base_url = other.base_url.clone();
        }
        if other.effort.is_some() {
            self.effort = other.effort.clone();
        }
    }
}

/// `[auxiliary]` config section with the six built-in task slots.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AuxiliarySection {
    #[serde(default, skip_serializing_if = "AuxiliaryTaskConfig::is_empty")]
    pub compression: AuxiliaryTaskConfig,
    #[serde(default, skip_serializing_if = "AuxiliaryTaskConfig::is_empty")]
    pub title: AuxiliaryTaskConfig,
    #[serde(default, skip_serializing_if = "AuxiliaryTaskConfig::is_empty")]
    pub search_summary: AuxiliaryTaskConfig,
    #[serde(default, skip_serializing_if = "AuxiliaryTaskConfig::is_empty")]
    pub vision: AuxiliaryTaskConfig,
    #[serde(default, skip_serializing_if = "AuxiliaryTaskConfig::is_empty")]
    pub curator: AuxiliaryTaskConfig,
    #[serde(default, skip_serializing_if = "AuxiliaryTaskConfig::is_empty")]
    pub memory_consolidation: AuxiliaryTaskConfig,
}

impl AuxiliarySection {
    /// Overlay a higher-precedence layer per task and per set field.
    pub fn merge_from(&mut self, other: &Self) {
        self.compression.merge_from(&other.compression);
        self.title.merge_from(&other.title);
        self.search_summary.merge_from(&other.search_summary);
        self.vision.merge_from(&other.vision);
        self.curator.merge_from(&other.curator);
        self.memory_consolidation
            .merge_from(&other.memory_consolidation);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_each_task_pin_fields_and_rejects_unknowns() {
        let section: AuxiliarySection = toml::from_str(
            r#"
[title]
provider = "local"
model = "small"
base_url = "http://127.0.0.1:9000/v1"
effort = "low"

[compression]
provider = "auto"
model = ""

[search_summary]
model = "fast"
"#,
        )
        .unwrap();
        assert_eq!(section.title.provider.as_deref(), Some("local"));
        assert_eq!(section.title.model.as_deref(), Some("small"));
        assert_eq!(
            section.title.base_url.as_deref(),
            Some("http://127.0.0.1:9000/v1")
        );
        assert_eq!(section.title.effort.as_deref(), Some("low"));
        assert_eq!(section.compression.provider.as_deref(), Some("auto"));
        assert_eq!(section.compression.model.as_deref(), Some(""));
        assert_eq!(section.search_summary.model.as_deref(), Some("fast"));
        assert!(section.vision.is_empty());
        assert!(section.curator.is_empty());
        assert!(section.memory_consolidation.is_empty());

        assert!(toml::from_str::<AuxiliarySection>("[title]\napi_key = \"x\"\n").is_err());
        assert!(toml::from_str::<AuxiliarySection>("[bogus]\nmodel = \"x\"\n").is_err());
    }

    #[test]
    fn merge_overlays_set_fields_and_managed_resets_with_blank() {
        let mut base = AuxiliarySection {
            title: AuxiliaryTaskConfig {
                provider: Some("local".into()),
                model: Some("small".into()),
                base_url: Some("http://local/v1".into()),
                effort: None,
            },
            ..Default::default()
        };
        let overlay = AuxiliarySection {
            title: AuxiliaryTaskConfig {
                provider: Some("auto".into()),
                model: Some(String::new()),
                base_url: None,
                effort: Some("low".into()),
            },
            vision: AuxiliaryTaskConfig {
                model: Some("vision-model".into()),
                ..Default::default()
            },
            ..Default::default()
        };
        base.merge_from(&overlay);
        assert_eq!(base.title.provider.as_deref(), Some("auto"));
        assert_eq!(base.title.model.as_deref(), Some(""));
        // Unset overlay fields keep the lower layer.
        assert_eq!(base.title.base_url.as_deref(), Some("http://local/v1"));
        assert_eq!(base.title.effort.as_deref(), Some("low"));
        assert_eq!(base.vision.model.as_deref(), Some("vision-model"));
    }
}
