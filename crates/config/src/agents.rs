//! `[agents]` configuration: extra agent-file discovery directories.
//!
//! `extra_agent_dirs` entries may start with `~` (expanded against home by
//! `resolved_dirs`); relative paths are kept relative to the caller's base.

use std::path::{Path, PathBuf};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const EXTRA_AGENT_DIRS_ENV: &str = "OMNICODE_EXTRA_AGENT_DIRS";

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct AgentsSection {
    /// Additional directories scanned for agent `.md` files (scope: extra,
    /// below project and above user).
    pub extra_agent_dirs: Vec<String>,
}

impl AgentsSection {
    /// Extra directories with environment override (`OMNICODE_EXTRA_AGENT_DIRS`,
    /// path-list separated by `:` or `;`) and `~` expansion.
    pub fn resolved_dirs(&self, home: &Path) -> Vec<PathBuf> {
        let raw: Vec<String> = match std::env::var(EXTRA_AGENT_DIRS_ENV) {
            Ok(value) if !value.trim().is_empty() => value
                .split([':', ';'])
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect(),
            _ => self.extra_agent_dirs.clone(),
        };
        raw.into_iter()
            .filter(|entry| !entry.trim().is_empty())
            .map(|entry| expand_tilde(entry.trim(), home))
            .collect()
    }
}

fn expand_tilde(raw: &str, home: &Path) -> PathBuf {
    if raw == "~" {
        return home.to_path_buf();
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return home.join(rest);
    }
    PathBuf::from(raw)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_tilde_and_parses_section() {
        let section: AgentsSection =
            toml::from_str("extra_agent_dirs = [\"~/agents\", \"./local-agents\", \"\"]\n")
                .unwrap();
        assert_eq!(section.extra_agent_dirs.len(), 3);
        let dirs = section.resolved_dirs(Path::new("/home/u"));
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/home/u/agents"),
                PathBuf::from("./local-agents")
            ]
        );
    }

    #[test]
    fn unknown_fields_are_rejected() {
        assert!(toml::from_str::<AgentsSection>("bogus = 1\n").is_err());
    }
}
