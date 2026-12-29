//! Ordered auxiliary fallback model chains (spec 0046b).
//!
//! Pure route planning kept configuration-free; the SDK resolves each
//! candidate route into a provider runtime. Candidates preserve order,
//! deduplicate identical endpoint/model pairs and optionally append the main
//! model as the last fallback.

use crate::auxiliary::{AuxRouteOverride, AuxTask, ResolvedAuxRoute, resolve_aux_route};

/// One fallback model route.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FallbackEntry {
    pub provider: String,
    pub model: String,
    pub base_url: Option<String>,
    pub effort: Option<String>,
}

impl FallbackEntry {
    pub fn new(provider: impl Into<String>, model: impl Into<String>) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
            base_url: None,
            effort: None,
        }
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = Some(base_url.into());
        self
    }

    pub fn with_effort(mut self, effort: impl Into<String>) -> Self {
        self.effort = Some(effort.into());
        self
    }
}

/// Ordered fallback policy for one auxiliary task.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FallbackPlan {
    pub entries: Vec<FallbackEntry>,
    /// Append the main provider/model as the final fallback when different.
    pub include_main: bool,
}

impl FallbackPlan {
    pub fn new(entries: Vec<FallbackEntry>, include_main: bool) -> Self {
        Self {
            entries,
            include_main,
        }
    }

    /// Build the ordered candidate list: primary, configured fallback entries
    /// in order, then the main model when enabled. Duplicate endpoint/model
    /// pairs are skipped.
    pub fn candidate_routes(
        &self,
        primary: &ResolvedAuxRoute,
        main_provider: &str,
        main_model: &str,
        main_effort: Option<&str>,
    ) -> Vec<ResolvedAuxRoute> {
        let mut out = vec![primary.clone()];
        for entry in &self.entries {
            if entry.provider.trim().is_empty() || entry.model.trim().is_empty() {
                continue;
            }
            let overrides = AuxRouteOverride {
                provider: Some(entry.provider.clone()),
                model: Some(entry.model.clone()),
                base_url: entry.base_url.clone(),
                effort: entry.effort.clone(),
            };
            let route = resolve_aux_route(
                primary.task,
                &overrides,
                main_provider,
                main_model,
                main_effort,
            );
            if !contains_route(&out, &route) {
                out.push(route);
            }
        }
        if self.include_main {
            let route = resolve_aux_route(
                primary.task,
                &AuxRouteOverride::default(),
                main_provider,
                main_model,
                main_effort,
            );
            if !contains_route(&out, &route) {
                out.push(route);
            }
        }
        out
    }
}

fn contains_route(routes: &[ResolvedAuxRoute], candidate: &ResolvedAuxRoute) -> bool {
    routes.iter().any(|route| {
        route.provider == candidate.provider
            && route.model == candidate.model
            && route.base_url == candidate.base_url
    })
}

/// One failed candidate in a fallback ladder run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CandidateFailure {
    pub provider: String,
    pub model: String,
    pub error: String,
}

/// Typed exhaustion error reported by an auxiliary fallback ladder.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("all {attempts} auxiliary model candidate(s) failed for task '{task}'")]
pub struct FallbackExhausted {
    pub task: String,
    pub attempts: usize,
    pub failures: Vec<CandidateFailure>,
}

impl FallbackExhausted {
    pub fn new(task: AuxTask, failures: Vec<CandidateFailure>) -> Self {
        Self {
            task: task.to_string(),
            attempts: failures.len(),
            failures,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auxiliary::AuxRouteKind;

    #[test]
    fn candidates_preserve_order_dedupe_and_append_optional_main() {
        let primary = resolve_aux_route(
            AuxTask::Title,
            &AuxRouteOverride {
                provider: Some("aux".into()),
                model: Some("small".into()),
                ..Default::default()
            },
            "main",
            "main-model",
            Some("medium"),
        );
        let plan = FallbackPlan::new(
            vec![
                FallbackEntry::new("aux2", "backup-1"),
                FallbackEntry::new("aux", "small"),
                FallbackEntry::new("aux2", "backup-2").with_effort("low"),
            ],
            true,
        );
        let routes = plan.candidate_routes(&primary, "main", "main-model", Some("medium"));
        let labels: Vec<String> = routes
            .iter()
            .map(|route| format!("{}/{}", route.provider, route.model))
            .collect();
        assert_eq!(
            labels,
            vec![
                "aux/small",
                "aux2/backup-1",
                "aux2/backup-2",
                "main/main-model"
            ]
        );
        assert_eq!(routes[0].kind, AuxRouteKind::Pinned);
        assert_eq!(routes[1].kind, AuxRouteKind::Pinned);
        assert_eq!(routes[3].kind, AuxRouteKind::Auto);
        assert_eq!(routes[2].effort.as_deref(), Some("low"));

        let no_main = FallbackPlan::new(plan.entries, false).candidate_routes(
            &primary,
            "main",
            "main-model",
            Some("medium"),
        );
        assert_eq!(no_main.len(), 3);
        assert!(no_main.iter().all(|route| route.provider != "main"));
    }

    #[test]
    fn auto_primary_dedupes_main_fallback_and_exhaustion_is_typed() {
        let primary = resolve_aux_route(
            AuxTask::Compression,
            &AuxRouteOverride::default(),
            "main",
            "main-model",
            Some("medium"),
        );
        let routes = FallbackPlan::new(vec![], true).candidate_routes(
            &primary,
            "main",
            "main-model",
            Some("medium"),
        );
        assert_eq!(routes.len(), 1);
        let exhausted = FallbackExhausted::new(
            AuxTask::Title,
            vec![CandidateFailure {
                provider: "aux".into(),
                model: "small".into(),
                error: "exhausted".into(),
            }],
        );
        assert_eq!(exhausted.attempts, 1);
        assert!(exhausted.to_string().contains("title"));
    }
}
