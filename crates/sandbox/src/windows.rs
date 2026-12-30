//! Windows AppContainer + Job Object plan builder and capability probe
//! (spec 0031b).
//!
//! The pure builder validates/plan paths and produces the AppContainer
//! capability set, filesystem policy, and Job Object limits. The probe checks
//! for the Win32 AppContainer/Job APIs on Windows; every runtime entry point
//! returns a typed unsupported error on other platforms.

use std::path::PathBuf;

use crate::paths::{is_contained, normalize_mount_path};
use crate::types::{CgroupLimits, SandboxAvailability, SandboxError, SandboxPlan, SandboxPolicy};

/// Deterministic AppContainer profile name used for the sandbox.
pub const APP_CONTAINER_NAME: &str = "OmniCode.Sandbox";
/// Capability granted only when the policy shares the network.
pub const INTERNET_CLIENT_CAPABILITY: &str = "internetClient";

/// Job Object limits derived from the sandbox policy (cgroup limits map to
/// process memory and active-process counts on Windows).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowsJobLimits {
    pub memory_bytes: Option<u64>,
    pub active_processes: Option<u32>,
}

impl WindowsJobLimits {
    pub fn from_limits(limits: &CgroupLimits) -> Self {
        Self {
            memory_bytes: limits.memory_bytes,
            active_processes: limits
                .pids_max
                .map(|value| value.min(u32::MAX as u64) as u32),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.memory_bytes.is_none() && self.active_processes.is_none()
    }
}

/// Pure AppContainer + Job Object execution policy for one command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppContainerPlan {
    pub container_name: String,
    pub capabilities: Vec<String>,
    pub command: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    pub workspace: PathBuf,
    pub workspace_writable: bool,
    pub write_allowlist: Vec<String>,
    pub system_paths: Vec<String>,
    pub tmpfs_paths: Vec<String>,
    pub deny_read_paths: Vec<String>,
    pub share_network: bool,
    pub job: WindowsJobLimits,
}

fn has_unsafe_chars(value: &str) -> bool {
    value.contains('\0') || value.contains('\n') || value.contains('\r')
}

fn is_windows_absolute(value: &str) -> bool {
    let bytes = value.as_bytes();
    (bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && (bytes[2] == b'\\' || bytes[2] == b'/'))
        || value.starts_with("\\\\")
}

/// Normalize a POSIX path (used by cross-host tests/policies) or a Windows
/// drive/UNC path lexically; rejects traversal above the root and root-only
/// paths.
fn normalize_windows_path(value: &str, label: &str) -> Result<String, SandboxError> {
    if value.is_empty() || has_unsafe_chars(value) {
        return Err(SandboxError::InvalidRequest(format!(
            "{label} must be a non-empty path without NUL or newline characters"
        )));
    }
    if !is_windows_absolute(value) {
        return normalize_mount_path(value, label);
    }
    if let Some(stripped) = value.strip_prefix("\\\\") {
        let mut parts = stripped.split(['\\', '/']);
        let server = parts.next().unwrap_or("");
        let share = parts.next().unwrap_or("");
        if server.is_empty() || share.is_empty() {
            return Err(SandboxError::InvalidRequest(format!(
                "{label} must be an absolute UNC path: {value}"
            )));
        }
        let mut components: Vec<&str> = Vec::new();
        for part in parts {
            match part {
                "" | "." => {}
                ".." => {
                    if components.pop().is_none() {
                        return Err(SandboxError::PathEscape(format!(
                            "path escapes the Windows root: {value}"
                        )));
                    }
                }
                normal => components.push(normal),
            }
        }
        if components.is_empty() {
            return Err(SandboxError::InvalidRequest(format!(
                "{label} must not be a filesystem root: {value}"
            )));
        }
        return Ok(format!("\\\\{server}\\{share}\\{}", components.join("\\")));
    }
    let drive = &value[..2];
    let mut components: Vec<&str> = Vec::new();
    for part in value[2..].split(['\\', '/']) {
        match part {
            "" | "." => {}
            ".." => {
                if components.pop().is_none() {
                    return Err(SandboxError::PathEscape(format!(
                        "path escapes the Windows root: {value}"
                    )));
                }
            }
            normal => components.push(normal),
        }
    }
    if components.is_empty() {
        return Err(SandboxError::InvalidRequest(format!(
            "{label} must not be a filesystem root: {value}"
        )));
    }
    Ok(format!("{drive}\\{}", components.join("\\")))
}

fn path_contains(root: &str, candidate: &str) -> bool {
    if is_windows_absolute(root) || is_windows_absolute(candidate) {
        if !(is_windows_absolute(root) && is_windows_absolute(candidate)) {
            return false;
        }
        let root = root.trim_end_matches(['\\', '/']).to_ascii_lowercase();
        let candidate = candidate.trim_end_matches(['\\', '/']).to_ascii_lowercase();
        if candidate == root {
            return true;
        }
        return candidate.starts_with(&root)
            && candidate
                .as_bytes()
                .get(root.len())
                .is_some_and(|b| *b == b'\\');
    }
    is_contained(root, candidate)
}

fn resolve_plan_paths(policy: &SandboxPolicy) -> Result<(String, String), SandboxError> {
    let workspace = normalize_windows_path(&policy.workspace.to_string_lossy(), "sandbox root")?;
    let requested = policy.cwd.to_string_lossy().to_string();
    let cwd = if is_windows_absolute(&requested) || requested.starts_with('/') {
        normalize_windows_path(&requested, "cwd")?
    } else {
        let separator = if is_windows_absolute(&workspace) {
            "\\"
        } else {
            "/"
        };
        let base = workspace.trim_end_matches(['\\', '/']);
        normalize_windows_path(&format!("{base}{separator}{requested}"), "cwd")?
    };
    if !path_contains(&workspace, &cwd) {
        return Err(SandboxError::PathEscape(format!(
            "path escapes the sandbox root: {requested}"
        )));
    }
    Ok((workspace, cwd))
}

fn normalize_mounts(
    values: &[String],
    label: &str,
    workspace: &str,
) -> Result<Vec<String>, SandboxError> {
    let mut out = Vec::new();
    for value in values {
        let normalized = normalize_windows_path(value, label)?;
        if path_contains(workspace, &normalized) || out.contains(&normalized) {
            continue;
        }
        out.push(normalized);
    }
    Ok(out)
}

/// Build the AppContainer/Job plan for a command (pure, all hosts).
pub fn build_appcontainer_plan(
    command_line: &str,
    shell_path: &str,
    policy: &SandboxPolicy,
) -> Result<AppContainerPlan, SandboxError> {
    if command_line.is_empty() {
        return Err(SandboxError::EmptyCommand);
    }
    if command_line.contains('\0') {
        return Err(SandboxError::InvalidRequest(
            "command must not contain NUL bytes".into(),
        ));
    }
    if shell_path.is_empty()
        || shell_path.contains('\0')
        || shell_path.contains('\n')
        || shell_path.contains('\r')
    {
        return Err(SandboxError::InvalidRequest(format!(
            "shell path must be an absolute path without shell metacharacters: {shell_path}"
        )));
    }
    if !shell_path.starts_with('/') && !is_windows_absolute(shell_path) {
        return Err(SandboxError::InvalidRequest(format!(
            "shell path must be an absolute path without shell metacharacters: {shell_path}"
        )));
    }
    let (workspace, cwd) = resolve_plan_paths(policy)?;
    let system_paths = normalize_mounts(&policy.system_paths, "system path", &workspace)?;
    let tmpfs_paths = normalize_mounts(&policy.tmpfs_paths, "tmpfs path", &workspace)?;
    let mut deny_read_paths = Vec::new();
    for value in &policy.deny_read_paths {
        deny_read_paths.push(normalize_windows_path(value, "deny_read_paths entry")?);
    }
    deny_read_paths.sort();
    deny_read_paths.dedup();
    let (workspace_writable, write_allowlist) = match &policy.write_allowlist {
        None => (true, Vec::new()),
        Some(allowlist) => {
            let mut normalized_allowlist = Vec::new();
            for value in allowlist {
                let normalized = normalize_windows_path(value, "write allowlist path")?;
                if !path_contains(&workspace, &normalized) {
                    return Err(SandboxError::PathEscape(format!(
                        "write allowlist path escapes workspace: {normalized}"
                    )));
                }
                if !normalized_allowlist.contains(&normalized) {
                    normalized_allowlist.push(normalized);
                }
            }
            (false, normalized_allowlist)
        }
    };
    let capabilities = if policy.share_network {
        vec![INTERNET_CLIENT_CAPABILITY.to_string()]
    } else {
        Vec::new()
    };
    Ok(AppContainerPlan {
        container_name: APP_CONTAINER_NAME.to_string(),
        capabilities,
        command: shell_path.to_string(),
        args: vec!["-c".to_string(), command_line.to_string()],
        cwd: cwd.into(),
        workspace: workspace.into(),
        workspace_writable,
        write_allowlist,
        system_paths,
        tmpfs_paths,
        deny_read_paths,
        share_network: policy.share_network,
        job: WindowsJobLimits::from_limits(&policy.cgroup_limits),
    })
}

/// Build a `SandboxPlan` carrying the pure `AppContainerPlan`.
pub fn build_appcontainer_sandbox_plan(
    command_line: &str,
    shell_path: &str,
    policy: &SandboxPolicy,
) -> Result<SandboxPlan, SandboxError> {
    let plan = build_appcontainer_plan(command_line, shell_path, policy)?;
    Ok(SandboxPlan {
        backend: "appcontainer",
        command: plan.command.clone(),
        args: plan.args.clone(),
        cwd: plan.cwd.clone(),
        linux: None,
        windows: Some(Box::new(plan)),
    })
}

/// Build the Job Object limits for a policy.
pub fn build_job_limits(policy: &SandboxPolicy) -> WindowsJobLimits {
    WindowsJobLimits::from_limits(&policy.cgroup_limits)
}

/// Whether the Windows AppContainer/Job APIs are available on this host.
pub fn appcontainer_api_available() -> bool {
    #[cfg(target_os = "windows")]
    {
        win_api::has_appcontainer_api()
    }
    #[cfg(not(target_os = "windows"))]
    {
        false
    }
}

/// Windows AppContainer is only supported on Windows with the Win32 APIs.
pub fn ensure_appcontainer_supported() -> Result<(), SandboxError> {
    if !cfg!(target_os = "windows") {
        return Err(SandboxError::UnsupportedOperation(format!(
            "Windows AppContainer is only supported on Windows (host platform: {})",
            std::env::consts::OS
        )));
    }
    if !appcontainer_api_available() {
        return Err(SandboxError::SandboxUnavailable(
            "Windows AppContainer APIs are unavailable on this system".into(),
        ));
    }
    Ok(())
}

/// Probe the AppContainer + Job Object capability on the host.
pub fn probe_appcontainer() -> SandboxAvailability {
    if !cfg!(target_os = "windows") {
        return SandboxAvailability::new(
            "appcontainer",
            false,
            None,
            Some(format!(
                "Windows AppContainer requires Windows (host platform: {})",
                std::env::consts::OS
            )),
        );
    }
    if appcontainer_api_available() {
        SandboxAvailability::new("appcontainer", true, None, None)
    } else {
        SandboxAvailability::new(
            "appcontainer",
            false,
            None,
            Some("Windows AppContainer APIs are unavailable on this system".into()),
        )
    }
}

#[cfg(target_os = "windows")]
mod win_api {
    use std::ffi::c_void;

    type Handle = *mut c_void;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn LoadLibraryW(name: *const u16) -> Handle;
        fn GetProcAddress(module: Handle, name: *const u8) -> *const c_void;
        fn FreeLibrary(module: Handle) -> i32;
    }

    fn load_has(dll: &str, symbols: &[&[u8]]) -> bool {
        let wide: Vec<u16> = dll.encode_utf16().chain(std::iter::once(0)).collect();
        let module = unsafe { LoadLibraryW(wide.as_ptr()) };
        if module.is_null() {
            return false;
        }
        let ok = symbols.iter().all(|symbol| {
            let mut name = symbol.to_vec();
            name.push(0);
            !unsafe { GetProcAddress(module, name.as_ptr() as *const u8) }.is_null()
        });
        unsafe { FreeLibrary(module) };
        ok
    }

    pub fn has_appcontainer_api() -> bool {
        load_has(
            "userenv.dll",
            &[
                &b"DeriveAppContainerSidFromAppContainerName"[..],
                &b"CreateAppContainerProfile"[..],
            ],
        ) && load_has(
            "kernel32.dll",
            &[
                &b"CreateJobObjectW"[..],
                &b"AssignProcessToJobObject"[..],
                &b"SetInformationJobObject"[..],
            ],
        )
    }
}
