//! Identity configuration: `[identity]` name and slug plus env overrides.
//!
//! - `name` is what the agent calls itself in the system prompt (default `OmniCode`).
//! - `slug` is the `User-Agent` product token / MCP client name; empty derives from
//!   `name` by lowercasing and folding non-alphanumeric runs to `-`.

use std::env;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const IDENTITY_NAME_ENV: &str = "OMNICODE_IDENTITY_NAME";
pub const IDENTITY_SLUG_ENV: &str = "OMNICODE_IDENTITY_SLUG";
pub const DEFAULT_NAME: &str = "OmniCode";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct IdentitySection {
    /// Name the agent calls itself in the system prompt.
    pub name: String,
    /// `User-Agent` product token and MCP client name (derived when empty).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub slug: String,
}

impl Default for IdentitySection {
    fn default() -> Self {
        Self {
            name: DEFAULT_NAME.to_string(),
            slug: String::new(),
        }
    }
}

/// Resolved identity after env overrides and slug derivation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedIdentity {
    pub name: String,
    pub slug: String,
}

impl IdentitySection {
    /// Resolve with env overrides: a non-empty env value wins; blank is ignored.
    pub fn resolve(&self) -> ResolvedIdentity {
        let name = env_nonblank(IDENTITY_NAME_ENV)
            .or_else(|| non_blank(&self.name))
            .unwrap_or_else(|| DEFAULT_NAME.to_string());
        let slug = env_nonblank(IDENTITY_SLUG_ENV)
            .or_else(|| non_blank(&self.slug))
            .map(|s| normalize_slug(&s))
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| normalize_slug(&name));
        ResolvedIdentity { name, slug }
    }
}

/// Normalize a slug: lowercase, non-alphanumeric runs → `-`, trimmed.
pub fn normalize_slug(input: &str) -> String {
    let mut out = String::new();
    let mut pending_dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_dash && !out.is_empty() {
                out.push('-');
            }
            pending_dash = false;
            out.push(ch.to_ascii_lowercase());
        } else {
            pending_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

fn env_nonblank(key: &str) -> Option<String> {
    env::var(key).ok().and_then(|v| non_blank(&v))
}

fn non_blank(value: &str) -> Option<String> {
    let trimmed = value.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_slugs() {
        assert_eq!(normalize_slug("OmniCode"), "omnicode");
        assert_eq!(normalize_slug("My  Agent__2!"), "my-agent-2");
        assert_eq!(normalize_slug("  --  "), "");
    }

    #[test]
    fn default_identity_and_slug_derivation() {
        let default = IdentitySection::default();
        assert_eq!(default.name, "OmniCode");
        let resolved = default.resolve();
        assert_eq!(resolved.name, "OmniCode");
        assert_eq!(resolved.slug, "omnicode");

        let custom = IdentitySection {
            name: "Astra Studio".into(),
            slug: String::new(),
        };
        let resolved = custom.resolve();
        assert_eq!(resolved.name, "Astra Studio");
        assert_eq!(resolved.slug, "astra-studio");
    }

    #[test]
    fn env_overrides_name_and_slug() {
        unsafe {
            env::remove_var(IDENTITY_NAME_ENV);
            env::remove_var(IDENTITY_SLUG_ENV);
        }
        let section = IdentitySection {
            name: "OmniCode".into(),
            slug: "custom".into(),
        };
        let resolved = section.resolve();
        assert_eq!(resolved.name, "OmniCode");
        assert_eq!(resolved.slug, "custom");

        unsafe {
            env::set_var(IDENTITY_NAME_ENV, "Scout");
            env::set_var(IDENTITY_SLUG_ENV, "scout-agent");
        }
        let resolved = section.resolve();
        assert_eq!(resolved.name, "Scout");
        assert_eq!(resolved.slug, "scout-agent");

        // Blank env values are ignored (config value wins).
        unsafe {
            env::set_var(IDENTITY_NAME_ENV, "   ");
            env::set_var(IDENTITY_SLUG_ENV, "");
        }
        let resolved = section.resolve();
        assert_eq!(resolved.name, "OmniCode");
        assert_eq!(resolved.slug, "custom");

        unsafe {
            env::remove_var(IDENTITY_NAME_ENV);
            env::remove_var(IDENTITY_SLUG_ENV);
        }
    }
}
