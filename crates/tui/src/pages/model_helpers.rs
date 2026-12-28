//! Model picker display helpers (provider labels, effort labels, aliases).

use crate::catalog::builtin_models;
use crate::state::{ModelChoice, pretty_model};

/// Display name for a provider id (builtin label when known).
pub fn provider_label(id: &str) -> String {
    match crate::catalog::builtin_provider(id) {
        Some(p) => p.label.to_string(),
        None => id.to_string(),
    }
}

pub(crate) fn effort_label(e: &str) -> String {
    match e {
        "on" => "On".into(),
        "off" => "Off".into(),
        other => {
            let mut c = other.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        }
    }
}

/// Whether effort switching is offered for a provider's models (used in ctor).
pub fn has_efforts(models: &[ModelChoice]) -> bool {
    models.iter().any(|m| !m.efforts.is_empty())
        || builtin_models().iter().any(|(_, _, e)| !e.is_empty())
}

/// Public helper for tests: pretty alias of the default builtin models.
pub fn default_model_alias(provider: &str, model: &str) -> String {
    format!("{provider}/{model}")
}

pub fn pretty(model: &str) -> String {
    pretty_model(model)
}
