//! OmniCode sandbox — bubblewrap execution plans, availability probe, policy
//! selection (old `Kaos/src/sandbox/*` + `Tools/src/os/bash/sandbox.ts`).
//!
//! ```text
//! SandboxMode + SandboxPolicy -> prepare(mode) -> SandboxPreparation
//!     Sandbox(plan) | Direct { reason } | Denied { message }
//! ```
//!
//! Backends: Linux bubblewrap (`bwrap`), Landlock (`landlock`), seccomp-bpf
//! (`seccomp`) and composed `bwrap+landlock` with optional cgroup v2 limits;
//! macOS Seatbelt (`seatbelt`); Windows AppContainer + Job Object
//! (`appcontainer`). `deny_read_paths` is enforced by Landlock and Seatbelt
//! (and modelled by AppContainer); plain `bwrap`/`seccomp` refuse it.

pub mod bwrap;
mod command;
pub mod linux;
pub mod paths;
pub mod probe;
pub mod seatbelt;
pub mod selection;
pub mod settings;
pub mod types;
pub mod windows;

pub use bwrap::{build_bwrap_args, build_bwrap_plan};
pub use linux::{
    BpfInsn, CGROUP_ROOT_ENV, CgroupAvailability, LandlockPathRule, LandlockProbe,
    LandlockRulesetPlan, PreparedCgroup, PreparedLandlock, PreparedPathRule, PreparedSeccomp,
    SandboxLaunch, SeccompArch, build_bwrap_landlock_plan, build_landlock_plan,
    build_landlock_ruleset, build_seccomp_filter, build_seccomp_plan, cgroup_availability_at,
    fs_access_for_abi, probe_cgroup, probe_landlock, probe_seccomp,
};
pub use paths::{
    is_contained, normalize_mount_path, normalize_sandbox_root, resolve_plan_paths,
    resolve_sandbox_path,
};
pub use probe::{
    SandboxProbe, probe_all, probe_appcontainer, probe_bwrap, probe_linux, probe_sandbox_exec,
    probe_seatbelt,
};
pub use seatbelt::{
    MACOS_SYSTEM_PATHS, build_seatbelt_plan, build_seatbelt_profile, ensure_seatbelt_supported,
};
pub use selection::{
    BACKEND_PREFERENCE, select_backend, select_backend_from_probe, select_backend_from_probe_with,
};
pub use settings::SandboxSettings;
pub use types::{
    CgroupLimits, DEFAULT_SYSTEM_PATHS, DEFAULT_TMPFS_PATHS, SandboxAvailability, SandboxError,
    SandboxMode, SandboxPlan, SandboxPolicy, SandboxPreparation, SandboxSelection,
    host_restriction_denial_message, sandbox_required_denial_message,
};
pub use windows::{
    APP_CONTAINER_NAME, AppContainerPlan, INTERNET_CLIENT_CAPABILITY, WindowsJobLimits,
    appcontainer_api_available, build_appcontainer_plan, build_appcontainer_sandbox_plan,
    build_job_limits, ensure_appcontainer_supported,
};

/// Environment variable naming the sandbox mode (old `OMNICODE_SANDBOX_MODE`).
pub const SANDBOX_MODE_ENV: &str = "OMNICODE_SANDBOX_MODE";
/// Environment variable pinning the backend (old `OMNICODE_SANDBOX_BACKEND`).
pub const SANDBOX_BACKEND_ENV: &str = "OMNICODE_SANDBOX_BACKEND";
/// Environment variable enabling shared network (old `OMNICODE_SANDBOX_NETWORK`).
pub const SANDBOX_NETWORK_ENV: &str = "OMNICODE_SANDBOX_NETWORK";
/// Environment variable with the write allowlist (old `OMNICODE_SANDBOX_WRITE_ROOTS`).
pub const SANDBOX_WRITE_ROOTS_ENV: &str = "OMNICODE_SANDBOX_WRITE_ROOTS";
/// Environment variable with comma-separated read-denied paths.
pub const SANDBOX_DENY_READ_PATHS_ENV: &str = "OMNICODE_SANDBOX_DENY_READ_PATHS";
/// Environment variable overriding cgroup v2 memory limit (MiB).
pub const SANDBOX_CGROUP_MEMORY_MB_ENV: &str = "OMNICODE_SANDBOX_CGROUP_MEMORY_MB";
/// Environment variable overriding cgroup v2 pids limit.
pub const SANDBOX_CGROUP_PIDS_MAX_ENV: &str = "OMNICODE_SANDBOX_CGROUP_PIDS_MAX";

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
    /// Full per-kernel probe; when set, backend selection/composition uses it.
    pub probe: Option<&'a SandboxProbe>,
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
        probe,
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
    let selection = match probe {
        Some(probe) => select_backend_from_probe_with(
            mode,
            probe,
            preferred_backend,
            !policy.deny_read_paths.is_empty(),
        ),
        None => select_backend(mode, availability, preferred_backend),
    };
    let Some(backend) = selection.backend else {
        if mode == SandboxMode::Required {
            return SandboxPreparation::Denied {
                message: sandbox_required_denial_message(&selection.message),
            };
        }
        if !policy.deny_read_paths.is_empty() {
            return SandboxPreparation::Denied {
                message: format!(
                    "Command not run: deny_read_paths is configured but no OS sandbox backend that \
                     can enforce it is available ({}). Install a backend that supports read \
                     denial (bubblewrap + landlock, or landlock on Linux) or remove deny_read_paths.",
                    selection.message
                ),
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
    let plan_result = build_plan_for_backend(backend, command_line, shell_path, &policy, probe);
    match plan_result {
        Ok(plan) => SandboxPreparation::Sandbox(plan),
        Err(err) => {
            // A probed-available backend that fails to build must fail closed:
            // never silently run the command unsandboxed.
            if mode == SandboxMode::Required {
                SandboxPreparation::Denied {
                    message: sandbox_required_denial_message(&err.to_string()),
                }
            } else {
                SandboxPreparation::Denied {
                    message: format!(
                        "Command not run: sandbox backend '{backend}' failed to prepare this \
                         command ({err}). The command was not executed unsandboxed."
                    ),
                }
            }
        }
    }
}

fn build_plan_for_backend(
    backend: &'static str,
    command_line: &str,
    shell_path: &str,
    policy: &SandboxPolicy,
    probe: Option<&SandboxProbe>,
) -> Result<SandboxPlan, SandboxError> {
    let abi = probe.and_then(|p| p.landlock_abi).unwrap_or(0);
    let cgroup = probe.map(|p| &p.cgroup);
    match backend {
        "bwrap" => {
            let mut plan = build_bwrap_plan(command_line, shell_path, policy)?;
            if !policy.cgroup_limits.is_empty() {
                let availability = cgroup.ok_or_else(|| {
                    SandboxError::SandboxUnavailable(
                        "cgroup limits requested but no cgroup availability was probed".into(),
                    )
                })?;
                let launch =
                    SandboxLaunch::empty().with_cgroup(&policy.cgroup_limits, availability)?;
                plan.linux = Some(Box::new(launch));
            }
            Ok(plan)
        }
        "landlock" => build_landlock_plan(command_line, shell_path, policy, abi, cgroup),
        "seccomp" => build_seccomp_plan(command_line, shell_path, policy, cgroup),
        "bwrap+landlock" => {
            build_bwrap_landlock_plan(command_line, shell_path, policy, abi, cgroup)
        }
        "seatbelt" => crate::seatbelt::build_seatbelt_plan(command_line, shell_path, policy),
        "appcontainer" => {
            #[cfg(target_os = "windows")]
            {
                let _ = (command_line, shell_path, policy);
                Err(SandboxError::UnsupportedOperation(
                    "Windows AppContainer execution is not wired into the task launcher yet;                      refusing to run unsandboxed"
                        .into(),
                ))
            }
            #[cfg(not(target_os = "windows"))]
            {
                crate::windows::build_appcontainer_sandbox_plan(command_line, shell_path, policy)
            }
        }
        other => Err(SandboxError::UnsupportedOperation(format!(
            "unknown sandbox backend {other}"
        ))),
    }
}
