//! Shell-policy assembly for a prompt turn: resolves the dangerous-command
//! guard toggle, loads the configured exec-policy file (fail-closed on a
//! broken file, old `loadExecPolicyFromConfig`), and resolves the sandbox
//! settings from `[sandbox]` + env.

use std::path::Path;
use std::sync::Arc;

use omnicode_agent::ShellPolicy;
use omnicode_config::Config;
use omnicode_sandbox::{CgroupLimits, SandboxMode, SandboxSettings};
use omnicode_shell_policy::{
    dangerous_guard_enabled, read_exec_policy_file, resolve_exec_policy_path,
};

use crate::errors::{SdkError, SdkResult};

/// Build the turn's shell policy. `home` is the Omnicode home (where
/// `config.toml` lives); relative exec-policy paths resolve there, never
/// against the workspace.
pub fn shell_policy_for(config: &Config, home: &Path) -> SdkResult<ShellPolicy> {
    let env: Vec<(String, String)> = std::env::vars().collect();
    let dangerous_guard = config
        .permissions
        .dangerous_command_guard
        .unwrap_or_else(|| dangerous_guard_enabled(&env));
    let exec = match config.permissions.exec_policy.as_deref() {
        Some(configured) if !configured.trim().is_empty() => {
            let os_home = std::env::var_os("HOME")
                .map(std::path::PathBuf::from)
                .unwrap_or_else(|| home.to_path_buf());
            let path = resolve_exec_policy_path(configured.trim(), home, &os_home);
            Some(read_exec_policy_file(&path).map_err(|e| {
                SdkError::config(format!("exec policy {}: {}", path.display(), e.message))
            })?)
        }
        _ => None,
    };
    let resolved = config.sandbox.resolve();
    let mode = SandboxMode::parse(&resolved.mode).unwrap_or(SandboxMode::Off);
    let sandbox = SandboxSettings {
        mode,
        backend: resolved.backend,
        network_shared: resolved.network_shared,
        write_roots: resolved.write_roots,
        deny_read_paths: resolved.deny_read_paths,
        cgroup_limits: CgroupLimits {
            memory_bytes: resolved
                .cgroup_memory_mb
                .map(|mb| mb.saturating_mul(1024 * 1024)),
            pids_max: resolved.cgroup_pids_max,
        },
    };
    Ok(ShellPolicy {
        exec,
        dangerous_guard,
        sandbox: Some(Arc::new(sandbox)),
        shell_path: "/bin/bash".into(),
    })
}
