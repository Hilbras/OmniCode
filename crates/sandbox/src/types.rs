//! Sandbox types: mode, policy, plan, availability, selection, typed errors.
//!
//! Mirrors the old `Kaos/src/sandbox/types.ts` shape with only the Linux
//! bubblewrap backend wired (the reference set has no other backend that can
//! enforce on Linux).

use std::path::PathBuf;

/// Execution mode for shell commands (old `BashSandboxMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SandboxMode {
    /// Never wrap commands (old `off`).
    Off,
    /// Wrap when a backend is available; fall back to direct execution with a
    /// reason (old `auto`).
    Auto,
    /// Require a backend; refuse to run when unavailable (old `required`).
    Required,
}

impl SandboxMode {
    /// Parse `off` | `auto` | `required` (case-insensitive, trimmed).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "0" | "false" => Some(Self::Off),
            "auto" | "on" | "1" | "true" => Some(Self::Auto),
            "required" | "require" | "strict" => Some(Self::Required),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::Required => "required",
        }
    }
}

/// Typed sandbox failure (old `SandboxFailureCode`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SandboxError {
    #[error("sandbox command must contain at least one argument")]
    EmptyCommand,
    #[error("{0}")]
    InvalidRequest(String),
    #[error("{0}")]
    PathEscape(String),
    #[error("{0}")]
    UnsupportedOperation(String),
    /// A requested sandbox backend or kernel facility is not available.
    #[error("sandbox unavailable: {0}")]
    SandboxUnavailable(String),
}

/// What a sandboxed process may see (old `SandboxPolicy`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPolicy {
    /// Workspace root: bound read-write inside the sandbox (absolute, not `/`).
    pub workspace: PathBuf,
    /// Working directory inside the workspace (absolute, contained in workspace).
    pub cwd: PathBuf,
    /// Share the host network namespace (default: deny network).
    pub share_network: bool,
    /// Extra read-only system paths (defaults to [`DEFAULT_SYSTEM_PATHS`]).
    pub system_paths: Vec<String>,
    /// Writable tmpfs paths (defaults to `/tmp`).
    pub tmpfs_paths: Vec<String>,
    /// Optional write allowlist: when set, the workspace is read-only and only
    /// these contained paths are bound read-write.
    pub write_allowlist: Option<Vec<String>>,
    /// Paths that must not be readable by the sandboxed process.
    pub deny_read_paths: Vec<String>,
    /// Optional cgroup v2 resource limits (Linux).
    pub cgroup_limits: CgroupLimits,
}

/// Optional cgroup v2 limits applied to the sandboxed process.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CgroupLimits {
    /// `memory.max` in bytes.
    pub memory_bytes: Option<u64>,
    /// `pids.max` count.
    pub pids_max: Option<u64>,
}

impl CgroupLimits {
    pub fn is_empty(&self) -> bool {
        self.memory_bytes.is_none() && self.pids_max.is_none()
    }
}

/// Default read-only system paths (old `DEFAULT_SANDBOX_SYSTEM_PATHS`).
pub const DEFAULT_SYSTEM_PATHS: &[&str] = &[
    "/usr",
    "/bin",
    "/sbin",
    "/lib",
    "/lib64",
    "/etc",
    "/nix/store",
];

/// Default tmpfs paths (old `DEFAULT_SANDBOX_TMPFS_PATHS`).
pub const DEFAULT_TMPFS_PATHS: &[&str] = &["/tmp"];

impl SandboxPolicy {
    /// A policy with the default system/tmpfs paths and no network.
    pub fn new(workspace: impl Into<PathBuf>, cwd: impl Into<PathBuf>) -> Self {
        Self {
            workspace: workspace.into(),
            cwd: cwd.into(),
            share_network: false,
            system_paths: DEFAULT_SYSTEM_PATHS.iter().map(|s| s.to_string()).collect(),
            tmpfs_paths: DEFAULT_TMPFS_PATHS.iter().map(|s| s.to_string()).collect(),
            write_allowlist: None,
            deny_read_paths: Vec::new(),
            cgroup_limits: CgroupLimits::default(),
        }
    }
}

/// The concrete argv to run: `command` + `args` with `cwd` inside the sandbox.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxPlan {
    pub backend: &'static str,
    pub command: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// In-process Linux enforcement applied in the child before `exec`
    /// (Landlock, seccomp-bpf, cgroup limits); `None` for plain `bwrap`.
    pub linux: Option<Box<crate::linux::SandboxLaunch>>,
    /// Windows AppContainer + Job Object policy for the `appcontainer` backend.
    pub windows: Option<Box<crate::windows::AppContainerPlan>>,
}

/// Result of probing the bubblewrap backend (old `SandboxAvailability`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxAvailability {
    pub backend: &'static str,
    pub available: bool,
    pub version: Option<String>,
    pub reason: Option<String>,
}

impl SandboxAvailability {
    pub fn new(
        backend: &'static str,
        available: bool,
        version: Option<String>,
        reason: Option<String>,
    ) -> Self {
        Self {
            backend,
            available,
            version,
            reason,
        }
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            backend: "bwrap",
            available: false,
            version: None,
            reason: Some(reason.into()),
        }
    }
}

/// Backend selection outcome (old `SandboxSelection`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxSelection {
    pub backend: Option<&'static str>,
    pub enabled: bool,
    pub reason: &'static str,
    pub message: String,
    pub availability: Option<SandboxAvailability>,
}

/// What the Bash tool should do for one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SandboxPreparation {
    /// Run the command wrapped in the sandbox.
    Sandbox(SandboxPlan),
    /// Run directly (sandbox off, or unavailable in auto mode).
    Direct { reason: Option<String> },
    /// Refuse to run (required mode with no usable sandbox).
    Denied { message: String },
}

/// Old `sandboxRequiredDenialMessage` copy: fail closed with the reason named.
pub fn sandbox_required_denial_message(reason: &str) -> String {
    format!(
        "Command not run: OMNICODE_SANDBOX_MODE=required and no OS sandbox backend could be used \
         for this command ({reason}). Retrying will not help - the sandbox is prepared before \
         the command starts, so every attempt is refused the same way. Do not try to express the \
         command differently; ask the user to install or enable a sandbox backend (for example \
         bubblewrap on Linux), or to relax OMNICODE_SANDBOX_MODE."
    )
}

/// Old `hostRestrictionDenialMessage` copy: an exec-policy `hosts` amendment
/// cannot be enforced, so the command must not run unconfined.
pub fn host_restriction_denial_message(allowed_hosts: &[String]) -> String {
    format!(
        "Command not run: the exec policy restricts this command to network host(s) {}, and the \
         runtime cannot yet confine a process's network to specific hosts. Run the command \
         yourself, or remove the `hosts` field from the exec-policy rule if unrestricted network \
         access is acceptable.",
        allowed_hosts.join(", ")
    )
}
