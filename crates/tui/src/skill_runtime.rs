//! Skill catalog for the TUI: built-in skills + discovered external skills,
//! `/skills` rows, dynamic `/skill:<name>` / shorthand / dotted dispatch and
//! completion rows (spec 0028a).

use omnicode_sdk::plugins_runtime::skill_roots_with_dirs;
use omnicode_sdk::skills::{ActivateError, Activation, Catalog};

use crate::app::{App, TranscriptKind};
use crate::state::{AppState, SkillRow};

/// Discover built-in + external skills (policy-filtered) for this app state.
pub fn skill_catalog(state: &AppState) -> Catalog {
    let mut skills = crate::builtin_skills::catalog_skills();
    let roots = skill_roots_with_dirs(
        &state.home,
        &state.work_dir,
        &[],
        state.trusted,
        &state.config,
        &state.skills_dirs,
    );
    if let Ok(found) = omnicode_sdk::skills::discover(&roots) {
        let allowed = omnicode_sdk::policy_gate::filter_skills(&state.config, found.skills);
        skills.extend(allowed);
    }
    Catalog::new(skills)
}

impl AppState {
    /// Discover skills for the workspace (`/skills` rows).
    pub fn skill_rows(&self) -> Vec<SkillRow> {
        skill_catalog(self)
            .list()
            .iter()
            .map(|skill| SkillRow {
                name: skill.name.clone(),
                description: skill.description.clone(),
                source: format!("{:?}", skill.source).to_lowercase(),
                trust: match skill.trust {
                    omnicode_sdk::skills::Trust::Trusted => "trusted".into(),
                    omnicode_sdk::skills::Trust::Untrusted => "untrusted".into(),
                },
            })
            .collect()
    }
}

impl App {
    /// Dynamic skill completions for the slash popup (external skills not
    /// already listed as built-in commands).
    pub(crate) fn skill_completions(&self) -> Vec<crate::commands::SkillCompletion> {
        skill_catalog(&self.state)
            .list()
            .iter()
            .filter(|skill| {
                !matches!(skill.source, omnicode_sdk::skills::SkillSource::Builtin)
                    && crate::commands::find(&skill.name).is_none()
            })
            .map(|skill| crate::commands::SkillCompletion {
                name: skill.name.clone(),
                description: skill.description.clone(),
            })
            .collect()
    }

    /// Try activating a skill by name (`/skill:<name>`, shorthand `/<name>` or
    /// dotted `parent.sub`). Returns false when no such skill exists.
    pub(crate) fn try_dispatch_skill(&mut self, requested: &str, args: &str) -> bool {
        let catalog = skill_catalog(&self.state);
        let normalized = omnicode_sdk::skills::normalize_name(requested);
        let (name, dispatch_args) = if catalog.get(&normalized).is_some() {
            (normalized, args.trim().to_string())
        } else if let Some((parent, sub)) = normalized.rsplit_once('.') {
            if catalog.get(parent).is_none() || sub.is_empty() {
                return false;
            }
            let merged = if args.trim().is_empty() {
                sub.to_string()
            } else {
                format!("{sub} {}", args.trim())
            };
            (parent.to_string(), merged)
        } else {
            return false;
        };
        match catalog.try_activate(&name, &dispatch_args, "user-slash") {
            Ok(activation) => {
                let display_args = (!dispatch_args.is_empty()).then_some(dispatch_args);
                self.activate_skill(activation, display_args);
                true
            }
            Err(ActivateError::NotFound(_)) => false,
            Err(error) => {
                self.add_transcript(TranscriptKind::Error, format!("Skill error: {error}"));
                false
            }
        }
    }

    /// Explicit `/skill:<name>` dispatch; reports unknown skills clearly.
    pub(crate) fn dispatch_skill_explicit(&mut self, requested: &str, args: &str) {
        let name = requested.trim();
        if name.is_empty() {
            self.add_transcript(TranscriptKind::Error, "Usage: /skill:<name> [args]");
            return;
        }
        if !self.try_dispatch_skill(name, args) {
            self.add_transcript(TranscriptKind::Error, format!("Unknown skill: {name}"));
        }
    }

    /// Record the durable `skill_activated` event, show the old skill card and
    /// send the rendered skill block as a hidden (model-facing) prompt.
    pub(crate) fn activate_skill(&mut self, activation: Activation, args: Option<String>) {
        if let Ok(handle) = self.with_session_handle() {
            let _ = handle.append_event("skill_activated", activation.record);
        }
        self.add_transcript(
            TranscriptKind::SkillActivated {
                name: activation.name,
                args,
            },
            String::new(),
        );
        self.submit_hidden_prompt(&activation.block);
    }
}
