//! OmniCode sandbox — bubblewrap execution plans, availability probe, policy
//! selection (old `Kaos/src/sandbox/*` + `Tools/src/os/bash/sandbox.ts`).
//!
//! ```text
//! SandboxMode + SandboxPolicy -> prepare(mode) -> SandboxPreparation
//!     Sandbox(plan) | Direct { reason } | Denied { message }
//! ```
//!
//! Linux only: the only enforcement backend wired is bubblewrap (`bwrap`).
//! The old tree's seatbelt/windows backends are macOS/Windows-only and the
//! landlock backend was a reserved stub there; neither is wired here.

pub mod bwrap;
pub mod paths;
pub mod probe;
pub mod selection;
pub mod settings;
pub mod types;

pub use bwrap::{build_bwrap_args, build_bwrap_plan};
pub use paths::{
    is_contained, normalize_mount_path, normalize_sandbox_root, resolve_plan_paths,
    resolve_sandbox_path,
};
pub use probe::probe_bwrap;
pub use selection::select_backend;
pub use settings::SandboxSettings;
pub use types::{
    DEFAULT_SYSTEM_PATHS, DEFAULT_TMPFS_PATHS, SandboxAvailability, SandboxError, SandboxMode,
    SandboxPlan, SandboxPolicy, SandboxPreparation, SandboxSelection,
    host_restriction_denial_message, sandbox_required_denial_message,
};

/// Environment variable naming the sandbox mode (old `OMNICODE_SANDBOX_MODE`).
pub const SANDBOX_MODE_ENV: &str = "OMNICODE_SANDBOX_MODE";
/// Environment variable pinning the backend (old `OMNICODE_SANDBOX_BACKEND`).
pub const SANDBOX_BACKEND_ENV: &str = "OMNICODE_SANDBOX_BACKEND";
/// Environment variable enabling shared network (old `OMNICODE_SANDBOX_NETWORK`).
pub const SANDBOX_NETWORK_ENV: &str = "OMNICODE_SANDBOX_NETWORK";
/// Environment variable with the write allowlist (old `OMNICODE_SANDBOX_WRITE_ROOTS`).
pub const SANDBOX_WRITE_ROOTS_ENV: &str = "OMNICODE_SANDBOX_WRITE_ROOTS";

/// Resolve the sandbox mode from the environment (default `off`, old
/// `resolveBashSandboxMode`).
pub fn resolve_sandbox_mode(env: &[(String, String)]) -> SandboxMode {
    env.iter()
        .find(|(k, _)| k == SANDBOX_MODE_ENV)
        .and_then(|(_, v)| SandboxMode::parse(v))
        .unwrap_or(SandboxMode::Off)
}

/// Resolve the preferred backend pin (old `sandboxBackendPreference`).
pub fn resolve_backend_preference(env: &[(String, String)]) -> Option<String> {
    env.iter()
        .find(|(k, _)| k == SANDBOX_BACKEND_ENV)
        .map(|(_, v)| v.trim().to_ascii_lowercase())
        .filter(|v| !v.is_empty())
}

/// Whether network is shared (old `sandboxNetworkShared`).
pub fn resolve_network_shared(env: &[(String, String)]) -> bool {
    env.iter()
        .find(|(k, _)| k == SANDBOX_NETWORK_ENV)
        .map(|(_, v)| {
            matches!(
                v.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "shared"
            )
        })
        .unwrap_or(false)
}

/// Parse a comma-separated write allowlist (old `sandboxWriteAllowlist`).
pub fn resolve_write_roots(env: &[(String, String)]) -> Option<Vec<String>> {
    let raw = env.iter().find(|(k, _)| k == SANDBOX_WRITE_ROOTS_ENV)?;
    let roots: Vec<String> = raw
        .1
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    (!roots.is_empty()).then_some(roots)
}

/// Environment pairs from the process (tests inject a slice instead).
pub fn process_env() -> Vec<(String, String)> {
    std::env::vars().collect()
}

/// Inputs for one sandbox preparation decision.
#[derive(Debug, Clone)]
pub struct PrepareRequest<'a> {
    pub mode: SandboxMode,
    pub policy: SandboxPolicy,
    pub availability: &'a SandboxAvailability,
    pub preferred_backend: Option<&'a str>,
    pub network_shared: bool,
    pub write_roots: Option<Vec<String>>,
    pub command_line: &'a str,
    pub shell_path: &'a str,
    /// Exec-policy `hosts` amendment: always denied (network cannot be confined).
    pub allowed_hosts: Option<&'a [String]>,
}

/// Decide what to do for one command: sandbox it, run it directly, or deny.
pub fn prepare(req: PrepareRequest<'_>) -> SandboxPreparation {
    let PrepareRequest {
        mode,
        mut policy,
        availability,
        preferred_backend,
        network_shared,
        write_roots,
        command_line,
        shell_path,
        allowed_hosts,
    } = req;
    if let Some(hosts) = allowed_hosts
        && !hosts.is_empty()
    {
        return SandboxPreparation::Denied {
            message: host_restriction_denial_message(hosts),
        };
    }
    if mode == SandboxMode::Off {
        return SandboxPreparation::Direct { reason: None };
    }
    let selection = select_backend(mode, availability, preferred_backend);
    let Some(_backend) = selection.backend else {
        if mode == SandboxMode::Required {
            return SandboxPreparation::Denied {
                message: sandbox_required_denial_message(&selection.message),
            };
        }
        return SandboxPreparation::Direct {
            reason: Some(selection.message),
        };
    };
    policy.share_network = network_shared;
    if let Some(roots) = write_roots {
        policy.write_allowlist = Some(roots);
    }
    match build_bwrap_plan(command_line, shell_path, &policy) {
        Ok(plan) => SandboxPreparation::Sandbox(plan),
        Err(err) => {
            if mode == SandboxMode::Required {
                SandboxPreparation::Denied {
                    message: sandbox_required_denial_message(&err.to_string()),
                }
            } else {
                SandboxPreparation::Direct {
                    reason: Some(err.to_string()),
                }
            }
        }
    }
}
