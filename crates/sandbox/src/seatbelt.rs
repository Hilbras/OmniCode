//! macOS Seatbelt (sandbox-exec) profile builder and plan (spec 0031b).
//!
//! The profile denies by default, allows process execution and system reads,
//! workspace reads/writes (or read-only plus `write_allowlist`), tmp writes,
//! optional network, and appends explicit `deny file-read*` rules for
//! `deny_read_paths`. The builder is pure so profile text and policy
//! validation are testable on every host; only `probe_sandbox_exec` and
//! `ensure_seatbelt_supported` are host-gated.

use std::collections::BTreeSet;

use crate::paths::{is_contained, normalize_mount_path, resolve_plan_paths};
use crate::types::{SandboxError, SandboxPlan, SandboxPolicy};

/// macOS base read-only paths needed by shells and the dynamic loader.
pub const MACOS_SYSTEM_PATHS: &[&str] = &[
    "/System",
    "/Library",
    "/private/etc",
    "/private/var/db",
    "/dev",
];

const MACOS_TMP_ALIAS: &str = "/private/tmp";

/// Seatbelt is only enforceable on macOS; return a typed error elsewhere.
pub fn ensure_seatbelt_supported() -> Result<(), SandboxError> {
    if cfg!(target_os = "macos") {
        Ok(())
    } else {
        Err(SandboxError::UnsupportedOperation(format!(
            "macOS Seatbelt is only supported on macOS (host platform: {})",
            std::env::consts::OS
        )))
    }
}

fn profile_path(value: &str, label: &str) -> Result<String, SandboxError> {
    let normalized = normalize_mount_path(value, label)?;
    if normalized
        .chars()
        .any(|c| c == '"' || c == '\\' || c == '\0' || c.is_control())
    {
        return Err(SandboxError::InvalidRequest(format!(
            "{label} contains a character not allowed in a Seatbelt profile: {value}"
        )));
    }
    Ok(normalized)
}

fn push_subpaths(block: &mut String, paths: &[String]) {
    for path in paths {
        block.push_str("    (subpath \"");
        block.push_str(path);
        block.push_str("\")\n");
    }
}

/// Build the Seatbelt profile text for `policy`.
pub fn build_seatbelt_profile(policy: &SandboxPolicy) -> Result<String, SandboxError> {
    let (workspace, _cwd) = resolve_plan_paths(policy)?;
    // Workspace goes through the same profile-character validation as mounts.
    let workspace = profile_path(&workspace, "workspace")?;

    let mut read_paths: Vec<String> = Vec::new();
    let mut seen_read: BTreeSet<String> = BTreeSet::new();
    for value in policy
        .system_paths
        .iter()
        .map(String::as_str)
        .chain(MACOS_SYSTEM_PATHS.iter().copied())
    {
        let normalized = profile_path(value, "system path")?;
        if seen_read.insert(normalized.clone()) {
            read_paths.push(normalized);
        }
    }

    let mut tmp_paths: Vec<String> = Vec::new();
    let mut seen_tmp: BTreeSet<String> = BTreeSet::new();
    for value in &policy.tmpfs_paths {
        let normalized = profile_path(value, "tmpfs path")?;
        if seen_tmp.insert(normalized.clone()) {
            tmp_paths.push(normalized.clone());
        }
        if normalized == "/tmp" && seen_tmp.insert(MACOS_TMP_ALIAS.to_string()) {
            tmp_paths.push(MACOS_TMP_ALIAS.to_string());
        }
    }

    let mut write_paths: Vec<String> = Vec::new();
    let workspace_writable = policy.write_allowlist.is_none();
    if let Some(allowlist) = &policy.write_allowlist {
        let mut seen: BTreeSet<String> = BTreeSet::new();
        for value in allowlist {
            let normalized = profile_path(value, "write allowlist path")?;
            if !is_contained(&workspace, &normalized) {
                return Err(SandboxError::PathEscape(format!(
                    "write allowlist path escapes workspace: {normalized}"
                )));
            }
            if seen.insert(normalized.clone()) {
                write_paths.push(normalized);
            }
        }
    }

    let mut deny_paths: Vec<String> = Vec::new();
    for value in &policy.deny_read_paths {
        deny_paths.push(profile_path(value, "deny_read_paths entry")?);
    }
    deny_paths.sort();
    deny_paths.dedup();

    let mut text = String::new();
    text.push_str("(version 1)\n");
    text.push_str("(deny default)\n");
    text.push_str("(allow process*)\n");
    text.push_str("(allow signal (target self))\n");
    text.push_str("(allow sysctl-read)\n");
    text.push_str("(allow mach-lookup)\n");
    text.push_str("(allow file-read-metadata)\n");

    if !read_paths.is_empty() {
        text.push_str("(allow file-read*\n");
        push_subpaths(&mut text, &read_paths);
        text.push_str(")\n");
    }
    if !tmp_paths.is_empty() {
        text.push_str("(allow file-read* file-write*\n");
        push_subpaths(&mut text, &tmp_paths);
        text.push_str(")\n");
    }
    if workspace_writable {
        text.push_str("(allow file-read* file-write*\n");
        push_subpaths(&mut text, std::slice::from_ref(&workspace));
        text.push_str(")\n");
    } else {
        text.push_str("(allow file-read*\n");
        push_subpaths(&mut text, std::slice::from_ref(&workspace));
        text.push_str(")\n");
        if !write_paths.is_empty() {
            text.push_str("(allow file-read* file-write*\n");
            push_subpaths(&mut text, &write_paths);
            text.push_str(")\n");
        }
    }
    if policy.share_network {
        text.push_str("(allow network*)\n");
    } else {
        text.push_str("(deny network*)\n");
    }
    if !deny_paths.is_empty() {
        text.push_str("(deny file-read*\n");
        push_subpaths(&mut text, &deny_paths);
        text.push_str(")\n");
    }
    Ok(text)
}

/// Build a `sandbox-exec -p <profile> <shell> -c <command>` plan.
pub fn build_seatbelt_plan(
    command_line: &str,
    shell_path: &str,
    policy: &SandboxPolicy,
) -> Result<SandboxPlan, SandboxError> {
    let argv = crate::command::shell_argv(command_line, shell_path)?;
    let cwd = crate::command::plan_cwd(policy)?;
    let profile = build_seatbelt_profile(policy)?;
    let mut args = vec!["-p".to_string(), profile];
    args.extend(argv);
    Ok(SandboxPlan {
        backend: "seatbelt",
        command: "sandbox-exec".to_string(),
        args,
        cwd,
        linux: None,
        windows: None,
    })
}
