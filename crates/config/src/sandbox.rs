//! Sandbox configuration: `[sandbox]` table plus `OMNICODE_SANDBOX_*` env
//! overrides (old `Tools/src/os/bash/sandbox.ts` env bindings).

use std::env;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const SANDBOX_MODE_ENV: &str = "OMNICODE_SANDBOX_MODE";
pub const SANDBOX_BACKEND_ENV: &str = "OMNICODE_SANDBOX_BACKEND";
pub const SANDBOX_NETWORK_ENV: &str = "OMNICODE_SANDBOX_NETWORK";
pub const SANDBOX_WRITE_ROOTS_ENV: &str = "OMNICODE_SANDBOX_WRITE_ROOTS";
pub const SANDBOX_DENY_READ_PATHS_ENV: &str = "OMNICODE_SANDBOX_DENY_READ_PATHS";
pub const SANDBOX_CGROUP_MEMORY_MB_ENV: &str = "OMNICODE_SANDBOX_CGROUP_MEMORY_MB";
pub const SANDBOX_CGROUP_PIDS_MAX_ENV: &str = "OMNICODE_SANDBOX_CGROUP_PIDS_MAX";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct SandboxSection {
    /// Enforce an OS sandbox for shell commands when available.
    pub enabled: bool,
    /// Network allowlist for sandboxed processes (empty = deny all).
    pub net_allow: Vec<String>,
    /// Explicit mode `off` | `auto` | `required` (default from `enabled`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    /// Preferred backend pin (`bwrap`); a pin never substitutes another backend.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    /// Share the host network namespace (default: deny network).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network_shared: Option<bool>,
    /// Write allowlist inside the workspace (when set, the rest is read-only).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub write_roots: Vec<String>,
    /// Paths that must not be readable inside the sandbox (Landlock only;
    /// plain `bwrap` refuses the policy).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deny_read_paths: Vec<String>,
    /// Optional cgroup v2 memory limit in MiB.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cgroup_memory_mb: Option<u64>,
    /// Optional cgroup v2 pids limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cgroup_pids_max: Option<u64>,
}

impl Default for SandboxSection {
    fn default() -> Self {
        Self {
            enabled: true,
            net_allow: Vec::new(),
            mode: None,
            backend: None,
            network_shared: None,
            write_roots: Vec::new(),
            deny_read_paths: Vec::new(),
            cgroup_memory_mb: None,
            cgroup_pids_max: None,
        }
    }
}

/// Resolved sandbox settings (env wins over the config table).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedSandboxConfig {
    pub mode: String,
    pub backend: Option<String>,
    pub network_shared: bool,
    pub write_roots: Option<Vec<String>>,
    pub deny_read_paths: Vec<String>,
    pub cgroup_memory_mb: Option<u64>,
    pub cgroup_pids_max: Option<u64>,
}

impl SandboxSection {
    /// Resolve the section with env overrides.
    pub fn resolve(&self) -> ResolvedSandboxConfig {
        let mode = env_nonblank(SANDBOX_MODE_ENV)
            .map(|v| v.to_ascii_lowercase())
            .or_else(|| self.mode.clone().map(|v| v.trim().to_ascii_lowercase()))
            .unwrap_or_else(|| {
                if self.enabled {
                    "auto".to_string()
                } else {
                    "off".to_string()
                }
            });
        let mode = match mode.as_str() {
            "off" | "auto" | "required" => mode,
            _ => "off".to_string(),
        };
        let backend = env_nonblank(SANDBOX_BACKEND_ENV)
            .map(|v| v.to_ascii_lowercase())
            .or_else(|| self.backend.clone().map(|v| v.trim().to_ascii_lowercase()))
            .filter(|v| !v.is_empty());
        let network_shared = env_bool(SANDBOX_NETWORK_ENV)
            .or(self.network_shared)
            .unwrap_or(!self.net_allow.is_empty());
        let write_roots = match env_list(SANDBOX_WRITE_ROOTS_ENV) {
            Some(roots) => Some(roots),
            None if !self.write_roots.is_empty() => Some(self.write_roots.clone()),
            None => None,
        };
        let deny_read_paths = match env_list(SANDBOX_DENY_READ_PATHS_ENV) {
            Some(paths) => paths,
            None => self.deny_read_paths.clone(),
        };
        let cgroup_memory_mb = env_u64(SANDBOX_CGROUP_MEMORY_MB_ENV).or(self.cgroup_memory_mb);
        let cgroup_pids_max = env_u64(SANDBOX_CGROUP_PIDS_MAX_ENV).or(self.cgroup_pids_max);
        ResolvedSandboxConfig {
            mode,
            backend,
            network_shared,
            write_roots,
            deny_read_paths,
            cgroup_memory_mb,
            cgroup_pids_max,
        }
    }
}

fn env_nonblank(key: &str) -> Option<String> {
    let raw = env::var(key).ok()?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn env_bool(key: &str) -> Option<bool> {
    let raw = env::var(key).ok()?;
    match raw.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" | "shared" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

fn env_u64(key: &str) -> Option<u64> {
    let raw = env::var(key).ok()?;
    let value = raw.trim().parse::<u64>().ok()?;
    (value > 0).then_some(value)
}

fn env_list(key: &str) -> Option<Vec<String>> {
    let raw = env::var(key).ok()?;
    let items: Vec<String> = raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    (!items.is_empty()).then_some(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_auto_with_no_network() {
        let r = SandboxSection::default().resolve();
        assert_eq!(r.mode, "auto");
        assert_eq!(r.backend, None);
        assert!(!r.network_shared);
        assert_eq!(r.write_roots, None);
    }

    #[test]
    fn disabled_means_off() {
        let section = SandboxSection {
            enabled: false,
            ..Default::default()
        };
        assert_eq!(section.resolve().mode, "off");
    }

    #[test]
    fn explicit_mode_and_fields_resolve() {
        let section = SandboxSection {
            mode: Some("required".into()),
            backend: Some("bwrap".into()),
            network_shared: Some(true),
            write_roots: vec!["/ws/src".into()],
            ..Default::default()
        };
        let r = section.resolve();
        assert_eq!(r.mode, "required");
        assert_eq!(r.backend.as_deref(), Some("bwrap"));
        assert!(r.network_shared);
        assert_eq!(r.write_roots, Some(vec!["/ws/src".to_string()]));
    }

    #[test]
    fn net_allow_implies_shared_network() {
        let section = SandboxSection {
            net_allow: vec!["api.example.com".into()],
            ..Default::default()
        };
        assert!(section.resolve().network_shared);
    }

    #[test]
    fn deny_read_paths_and_cgroup_limits_resolve() {
        let section = SandboxSection {
            deny_read_paths: vec!["/ws/.env".into(), "/ws/secrets".into()],
            cgroup_memory_mb: Some(512),
            cgroup_pids_max: Some(64),
            ..Default::default()
        };
        let r = section.resolve();
        assert_eq!(r.deny_read_paths, vec!["/ws/.env", "/ws/secrets"]);
        assert_eq!(r.cgroup_memory_mb, Some(512));
        assert_eq!(r.cgroup_pids_max, Some(64));
        assert_eq!(r.write_roots, None);
    }
}
