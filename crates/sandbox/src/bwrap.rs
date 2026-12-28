//! Bubblewrap argv builder (old `Kaos/src/sandbox/bwrap.ts`).
//!
//! Profile: workspace bound read-write (or read-only + write allowlist),
//! system paths read-only, `/tmp` tmpfs, user/uts/pid/ipc/net namespaces
//! unshared by default, `--die-with-parent --new-session`.

use std::collections::BTreeSet;

use crate::paths::{is_contained, normalize_mount_path, resolve_plan_paths};
use crate::types::{SandboxError, SandboxPlan, SandboxPolicy};

fn has_unsafe_argument(value: &str) -> bool {
    value.contains('\0') || value.contains('\n') || value.contains('\r')
}

/// Build the full bwrap argv (`["--die-with-parent", ...]`) for one command.
pub fn build_bwrap_args(
    command: &[String],
    policy: &SandboxPolicy,
) -> Result<Vec<String>, SandboxError> {
    if command.is_empty() {
        return Err(SandboxError::EmptyCommand);
    }
    if command[0].is_empty() {
        return Err(SandboxError::InvalidRequest(
            "sandbox command executable must be a non-empty string".into(),
        ));
    }
    for argument in command {
        if has_unsafe_argument(argument) {
            return Err(SandboxError::InvalidRequest(
                "sandbox command arguments must not contain NUL or newline characters".into(),
            ));
        }
    }
    let (workspace, cwd) = resolve_plan_paths(policy)?;

    let mut system_paths: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for value in &policy.system_paths {
        let normalized = normalize_mount_path(value, "system path")?;
        if is_contained(&workspace, &normalized) || !seen.insert(normalized.clone()) {
            continue;
        }
        system_paths.push(normalized);
    }
    let mut tmpfs_paths: Vec<String> = Vec::new();
    let mut seen_tmpfs: BTreeSet<String> = BTreeSet::new();
    for value in &policy.tmpfs_paths {
        let normalized = normalize_mount_path(value, "tmpfs path")?;
        if is_contained(&workspace, &normalized) || !seen_tmpfs.insert(normalized.clone()) {
            continue;
        }
        tmpfs_paths.push(normalized);
    }

    let mut args: Vec<String> = vec![
        "--die-with-parent".into(),
        "--new-session".into(),
        "--unshare-user".into(),
        "--unshare-uts".into(),
        "--unshare-pid".into(),
        "--unshare-ipc".into(),
    ];
    if !policy.share_network {
        args.push("--unshare-net".into());
    }
    args.push("--proc".into());
    args.push("/proc".into());
    args.push("--dev".into());
    args.push("/dev".into());
    for path in &system_paths {
        args.push("--ro-bind-try".into());
        args.push(path.clone());
        args.push(path.clone());
    }
    // tmpfs mounts go BEFORE the workspace bind: a workspace under /tmp (the
    // common tempdir case) must stay visible and writable inside the sandbox.
    for path in &tmpfs_paths {
        args.push("--tmpfs".into());
        args.push(path.clone());
    }
    match &policy.write_allowlist {
        None => {
            args.push("--bind".into());
            args.push(workspace.clone());
            args.push(workspace.clone());
        }
        Some(allowlist) => {
            args.push("--ro-bind".into());
            args.push(workspace.clone());
            args.push(workspace.clone());
            let mut seen_write: BTreeSet<String> = BTreeSet::new();
            for value in allowlist {
                let normalized = normalize_mount_path(value, "write allowlist path")?;
                if !is_contained(&workspace, &normalized) {
                    return Err(SandboxError::PathEscape(format!(
                        "write allowlist path escapes workspace: {normalized}"
                    )));
                }
                if !seen_write.insert(normalized.clone()) {
                    continue;
                }
                args.push("--bind-try".into());
                args.push(normalized.clone());
                args.push(normalized);
            }
        }
    }
    args.push("--chdir".into());
    args.push(cwd);
    args.push("--".into());
    args.extend(command.iter().cloned());
    Ok(args)
}

/// Build the full sandbox plan for `command` (shell command line wrapped as
/// `bash -c <command>`), matching the old `createSandboxExecutionPlan` shell
/// mode.
pub fn build_bwrap_plan(
    command_line: &str,
    shell_path: &str,
    policy: &SandboxPolicy,
) -> Result<SandboxPlan, SandboxError> {
    if command_line.is_empty() {
        return Err(SandboxError::InvalidRequest(
            "command must be a non-empty string".into(),
        ));
    }
    if command_line.contains('\0') {
        return Err(SandboxError::InvalidRequest(
            "command must not contain NUL bytes".into(),
        ));
    }
    if !shell_path.starts_with('/') || shell_path.contains('\0') || shell_path.contains('\n') {
        return Err(SandboxError::InvalidRequest(format!(
            "shell path must be an absolute path without shell metacharacters: {shell_path}"
        )));
    }
    let argv = vec![
        shell_path.to_string(),
        "-c".to_string(),
        command_line.to_string(),
    ];
    let args = build_bwrap_args(&argv, policy)?;
    let (_, cwd) = resolve_plan_paths(policy)?;
    Ok(SandboxPlan {
        backend: "bwrap",
        command: "bwrap".to_string(),
        args,
        cwd: cwd.into(),
    })
}
