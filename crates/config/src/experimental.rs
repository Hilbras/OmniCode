//! `[experimental]` feature switches (spec 0022c). `memory` defaults on.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::cron::env_bool;

pub const EXPERIMENTAL_MEMORY_ENV: &str = "OMNICODE_EXPERIMENTAL_MEMORY";
pub const EXPERIMENTAL_FILE_RESTORE_ENV: &str = "OMNICODE_EXPERIMENTAL_FILE_RESTORE";

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct ExperimentalSection {
    /// Enable the experimental memory feature (default true; env wins).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<bool>,
    /// Enable history-backed file restore (`RestoreFile` / `/restore`; default
    /// false; env wins).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_restore: Option<bool>,
}

impl ExperimentalSection {
    /// Incremental layer merge: fields set in `other` replace this section's.
    pub fn merge_from(&mut self, other: &ExperimentalSection) {
        if other.memory.is_some() {
            self.memory = other.memory;
        }
        if other.file_restore.is_some() {
            self.file_restore = other.file_restore;
        }
    }

    /// Resolve the memory feature gate: env `OMNICODE_EXPERIMENTAL_MEMORY`
    /// wins, then config, then default `true`.
    pub fn resolve_memory(&self) -> bool {
        env_bool(EXPERIMENTAL_MEMORY_ENV)
            .or(self.memory)
            .unwrap_or(true)
    }

    /// Resolve the file-restore feature gate: env
    /// `OMNICODE_EXPERIMENTAL_FILE_RESTORE` wins, then config, then default
    /// `false`.
    pub fn resolve_file_restore(&self) -> bool {
        env_bool(EXPERIMENTAL_FILE_RESTORE_ENV)
            .or(self.file_restore)
            .unwrap_or(false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_unknown_fields() {
        assert!(ExperimentalSection::default().resolve_memory());
        assert!(!ExperimentalSection::default().resolve_file_restore());
        let parsed: ExperimentalSection = toml::from_str("memory = false\n").unwrap();
        assert_eq!(parsed.memory, Some(false));
        let restore: ExperimentalSection = toml::from_str("file_restore = true\n").unwrap();
        assert!(restore.resolve_file_restore());
        assert!(toml::from_str::<ExperimentalSection>("bogus = true\n").is_err());
    }
}
