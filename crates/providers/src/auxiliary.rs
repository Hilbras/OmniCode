//! Auxiliary model task identity and route resolution (spec 0046a).
//!
//! Providers stays configuration-free: the SDK maps `[auxiliary.<task>]`
//! into [`AuxRouteOverride`] and resolves endpoints/credentials. This module
//! owns the task names and the pure pinned-vs-auto route rule.

use std::fmt;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

/// Side-task slots that may use a dedicated model route.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum AuxTask {
    Compression,
    Title,
    SearchSummary,
    Vision,
    Curator,
    MemoryConsolidation,
}

impl AuxTask {
    /// Canonical task order.
    pub const ALL: [AuxTask; 6] = [
        AuxTask::Compression,
        AuxTask::Title,
        AuxTask::SearchSummary,
        AuxTask::Vision,
        AuxTask::Curator,
        AuxTask::MemoryConsolidation,
    ];

    /// Wire / TOML task name.
    pub fn as_str(self) -> &'static str {
        match self {
            AuxTask::Compression => "compression",
            AuxTask::Title => "title",
            AuxTask::SearchSummary => "search_summary",
            AuxTask::Vision => "vision",
            AuxTask::Curator => "curator",
            AuxTask::MemoryConsolidation => "memory_consolidation",
        }
    }

    /// Parse a task name (case-insensitive, trimmed).
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "compression" => Some(AuxTask::Compression),
            "title" => Some(AuxTask::Title),
            "search_summary" => Some(AuxTask::SearchSummary),
            "vision" => Some(AuxTask::Vision),
            "curator" => Some(AuxTask::Curator),
            "memory_consolidation" => Some(AuxTask::MemoryConsolidation),
            _ => None,
        }
    }
}

impl fmt::Display for AuxTask {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Per-task route override fields (`[auxiliary.<task>]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AuxRouteOverride {
    pub provider: Option<String>,
    pub model: Option<String>,
    pub base_url: Option<String>,
    pub effort: Option<String>,
}

/// Whether a task block pins its own route or follows the main model.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuxRouteKind {
    /// No routing field was pinned: the main provider/model route is used.
    Auto,
    /// A non-auto provider, a model or a base URL pinned the route.
    Pinned,
}

impl AuxRouteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            AuxRouteKind::Auto => "auto",
            AuxRouteKind::Pinned => "pinned",
        }
    }
}

/// One resolved auxiliary route before provider credentials/endpoint lookup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAuxRoute {
    pub task: AuxTask,
    pub kind: AuxRouteKind,
    /// Provider id (main provider for auto routes).
    pub provider: String,
    /// Model id (main model for auto routes or omitted fields).
    pub model: String,
    /// Endpoint override when the task block pinned one.
    pub base_url: Option<String>,
    /// Effective effort: task override, else the main model effort.
    pub effort: Option<String>,
}

fn nonblank(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|s| !s.is_empty())
}

/// Whether the task block pins a route: a non-empty non-`auto` provider, a
/// model or a base URL. An `effort`-only block stays on the auto route with
/// the task's effort override. `provider = "auto"` / blank model/base URL
/// placeholders mean "follow the main model".
pub fn route_is_pinned(overrides: &AuxRouteOverride) -> bool {
    nonblank(overrides.provider.as_deref())
        .is_some_and(|provider| !provider.eq_ignore_ascii_case("auto"))
        || nonblank(overrides.model.as_deref()).is_some()
        || nonblank(overrides.base_url.as_deref()).is_some()
}

/// Resolve one auxiliary task route from its override and the main model facts.
pub fn resolve_aux_route(
    task: AuxTask,
    overrides: &AuxRouteOverride,
    main_provider: &str,
    main_model: &str,
    main_effort: Option<&str>,
) -> ResolvedAuxRoute {
    let provider_override = nonblank(overrides.provider.as_deref())
        .filter(|provider| !provider.eq_ignore_ascii_case("auto"));
    let model_override = nonblank(overrides.model.as_deref());
    let base_url = nonblank(overrides.base_url.as_deref());
    let pinned = provider_override.is_some() || model_override.is_some() || base_url.is_some();
    let kind = if pinned {
        AuxRouteKind::Pinned
    } else {
        AuxRouteKind::Auto
    };
    let provider = match provider_override {
        Some(provider) => provider,
        None => main_provider.trim(),
    };
    let model = match model_override {
        Some(model) => model,
        None => main_model.trim(),
    };
    let effort = nonblank(overrides.effort.as_deref())
        .or_else(|| main_effort.map(str::trim).filter(|s| !s.is_empty()))
        .map(str::to_string);
    ResolvedAuxRoute {
        task,
        kind,
        provider: provider.to_string(),
        model: model.to_string(),
        base_url: pinned.then(|| base_url.map(str::to_string)).flatten(),
        effort,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: AuxRouteOverride = AuxRouteOverride {
        provider: None,
        model: None,
        base_url: None,
        effort: None,
    };

    #[test]
    fn tasks_roundtrip_all_names() {
        assert_eq!(AuxTask::ALL.len(), 6);
        for task in AuxTask::ALL {
            assert_eq!(AuxTask::parse(task.as_str()), Some(task));
            assert_eq!(
                serde_json::to_value(task).unwrap(),
                serde_json::Value::String(task.as_str().into())
            );
        }
        assert_eq!(AuxTask::parse(" Title "), Some(AuxTask::Title));
        assert_eq!(AuxTask::parse("unknown"), None);
    }

    #[test]
    fn empty_or_auto_route_follows_main_model() {
        let route = resolve_aux_route(
            AuxTask::Title,
            &NONE,
            "anthropic",
            "claude-sonnet",
            Some("high"),
        );
        assert_eq!(route.kind, AuxRouteKind::Auto);
        assert_eq!(route.provider, "anthropic");
        assert_eq!(route.model, "claude-sonnet");
        assert_eq!(route.base_url, None);
        assert_eq!(route.effort.as_deref(), Some("high"));

        let auto = AuxRouteOverride {
            provider: Some("auto".into()),
            model: Some("  ".into()),
            base_url: Some(String::new()),
            effort: None,
        };
        let route = resolve_aux_route(AuxTask::Vision, &auto, "openai", "gpt-5", Some("low"));
        assert_eq!(route.kind, AuxRouteKind::Auto);
        assert_eq!(route.provider, "openai");
        assert_eq!(route.model, "gpt-5");
        assert!(!route_is_pinned(&auto));
    }

    #[test]
    fn pinned_route_overrides_as_a_unit_and_fills_omitted_fields_from_main() {
        let pinned = AuxRouteOverride {
            provider: Some("local".into()),
            model: Some("small-model".into()),
            base_url: Some(" http://127.0.0.1:9000/v1 ".into()),
            effort: Some("low".into()),
        };
        let route = resolve_aux_route(
            AuxTask::Compression,
            &pinned,
            "anthropic",
            "claude-sonnet",
            Some("high"),
        );
        assert_eq!(route.kind, AuxRouteKind::Pinned);
        assert_eq!(route.provider, "local");
        assert_eq!(route.model, "small-model");
        assert_eq!(route.base_url.as_deref(), Some("http://127.0.0.1:9000/v1"));
        assert_eq!(route.effort.as_deref(), Some("low"));

        // Model-only pin keeps the main provider; provider-only pin keeps the main model.
        let model_only = AuxRouteOverride {
            model: Some("tiny".into()),
            ..Default::default()
        };
        let route = resolve_aux_route(AuxTask::Title, &model_only, "p", "m", None);
        assert_eq!(route.kind, AuxRouteKind::Pinned);
        assert_eq!(route.provider, "p");
        assert_eq!(route.model, "tiny");
        assert_eq!(route.base_url, None);

        let provider_only = AuxRouteOverride {
            provider: Some("openai".into()),
            ..Default::default()
        };
        let route = resolve_aux_route(AuxTask::Curator, &provider_only, "p", "m", Some("medium"));
        assert_eq!(route.provider, "openai");
        assert_eq!(route.model, "m");
        assert_eq!(route.effort.as_deref(), Some("medium"));
    }

    #[test]
    fn effort_only_override_stays_auto_route() {
        let effort = AuxRouteOverride {
            effort: Some("low".into()),
            ..Default::default()
        };
        assert!(!route_is_pinned(&effort));
        let route = resolve_aux_route(AuxTask::SearchSummary, &effort, "p", "m", Some("high"));
        assert_eq!(route.kind, AuxRouteKind::Auto);
        assert_eq!(route.effort.as_deref(), Some("low"));
    }
}
