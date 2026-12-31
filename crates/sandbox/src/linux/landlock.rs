//! Landlock ruleset builder, kernel probe and in-child enforcement.
//!
//! Filesystem access is allow-listed beneath path rules. Landlock cannot
//! subtract a nested path, so when `deny_read_paths` overlaps an allowed
//! directory the directory keeps only create/remove rights and every
//! non-denied child is granted explicitly. Network access handles TCP
//! bind/connect with no rules when the network is not shared.

use std::collections::BTreeSet;

use super::sys::last_errno;
use crate::paths::{is_contained, normalize_mount_path, resolve_plan_paths};
use crate::types::{SandboxError, SandboxPolicy};

pub const SYS_LANDLOCK_CREATE_RULESET: libc::c_long = 444;
pub const SYS_LANDLOCK_ADD_RULE: libc::c_long = 445;
pub const SYS_LANDLOCK_RESTRICT_SELF: libc::c_long = 446;
pub const LANDLOCK_CREATE_RULESET_VERSION: u32 = 1;
pub const LANDLOCK_RULE_PATH_BENEATH: u32 = 1;

pub const LANDLOCK_ACCESS_FS_EXECUTE: u64 = 1 << 0;
pub const LANDLOCK_ACCESS_FS_WRITE_FILE: u64 = 1 << 1;
pub const LANDLOCK_ACCESS_FS_READ_FILE: u64 = 1 << 2;
pub const LANDLOCK_ACCESS_FS_READ_DIR: u64 = 1 << 3;
pub const LANDLOCK_ACCESS_FS_REMOVE_DIR: u64 = 1 << 4;
pub const LANDLOCK_ACCESS_FS_REMOVE_FILE: u64 = 1 << 5;
pub const LANDLOCK_ACCESS_FS_MAKE_CHAR: u64 = 1 << 6;
pub const LANDLOCK_ACCESS_FS_MAKE_DIR: u64 = 1 << 7;
pub const LANDLOCK_ACCESS_FS_MAKE_REG: u64 = 1 << 8;
pub const LANDLOCK_ACCESS_FS_MAKE_SOCK: u64 = 1 << 9;
pub const LANDLOCK_ACCESS_FS_MAKE_FIFO: u64 = 1 << 10;
pub const LANDLOCK_ACCESS_FS_MAKE_BLOCK: u64 = 1 << 11;
pub const LANDLOCK_ACCESS_FS_MAKE_SYM: u64 = 1 << 12;
pub const LANDLOCK_ACCESS_FS_REFER: u64 = 1 << 13;
pub const LANDLOCK_ACCESS_FS_TRUNCATE: u64 = 1 << 14;
pub const LANDLOCK_ACCESS_FS_IOCTL_DEV: u64 = 1 << 15;

pub const LANDLOCK_ACCESS_NET_BIND_TCP: u64 = 1 << 0;
pub const LANDLOCK_ACCESS_NET_CONNECT_TCP: u64 = 1 << 1;

/// Access flags valid on a non-directory Landlock rule.
pub const LANDLOCK_FILE_ACCESS_MASK: u64 = LANDLOCK_ACCESS_FS_EXECUTE
    | LANDLOCK_ACCESS_FS_WRITE_FILE
    | LANDLOCK_ACCESS_FS_READ_FILE
    | LANDLOCK_ACCESS_FS_TRUNCATE;

/// Safe character devices granted read/write in Landlock-only mode so common
/// shell redirections (`>/dev/null`) keep working without exposing `/dev`.
pub const SAFE_DEVICE_PATHS: &[&str] = &[
    "/dev/null",
    "/dev/zero",
    "/dev/full",
    "/dev/urandom",
    "/dev/random",
];

/// Read-only kernel files bubblewrap reads for user-namespace uid mapping.
pub const SAFE_KERNEL_FILES: &[&str] = &[
    "/proc/sys/kernel/overflowuid",
    "/proc/sys/kernel/overflowgid",
];

/// Directory rights kept on a parent whose children are enumerated because a
/// nested path is denied.
pub(crate) const PARENT_DIR_ACCESS: u64 = LANDLOCK_ACCESS_FS_REMOVE_DIR
    | LANDLOCK_ACCESS_FS_REMOVE_FILE
    | LANDLOCK_ACCESS_FS_MAKE_CHAR
    | LANDLOCK_ACCESS_FS_MAKE_DIR
    | LANDLOCK_ACCESS_FS_MAKE_REG
    | LANDLOCK_ACCESS_FS_MAKE_SOCK
    | LANDLOCK_ACCESS_FS_MAKE_FIFO
    | LANDLOCK_ACCESS_FS_MAKE_BLOCK
    | LANDLOCK_ACCESS_FS_MAKE_SYM
    | LANDLOCK_ACCESS_FS_REFER;

/// Filesystem access mask supported by a Landlock ABI version.
pub fn fs_access_for_abi(abi: u32) -> u64 {
    let mut mask = LANDLOCK_ACCESS_FS_EXECUTE
        | LANDLOCK_ACCESS_FS_WRITE_FILE
        | LANDLOCK_ACCESS_FS_READ_FILE
        | LANDLOCK_ACCESS_FS_READ_DIR
        | LANDLOCK_ACCESS_FS_REMOVE_DIR
        | LANDLOCK_ACCESS_FS_REMOVE_FILE
        | LANDLOCK_ACCESS_FS_MAKE_CHAR
        | LANDLOCK_ACCESS_FS_MAKE_DIR
        | LANDLOCK_ACCESS_FS_MAKE_REG
        | LANDLOCK_ACCESS_FS_MAKE_SOCK
        | LANDLOCK_ACCESS_FS_MAKE_FIFO
        | LANDLOCK_ACCESS_FS_MAKE_BLOCK
        | LANDLOCK_ACCESS_FS_MAKE_SYM;
    if abi >= 2 {
        mask |= LANDLOCK_ACCESS_FS_REFER;
    }
    if abi >= 3 {
        mask |= LANDLOCK_ACCESS_FS_TRUNCATE;
    }
    if abi >= 5 {
        mask |= LANDLOCK_ACCESS_FS_IOCTL_DEV;
    }
    mask
}

/// One logical path rule in a ruleset plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandlockPathRule {
    pub path: String,
    pub access: u64,
}

/// Pure Landlock ruleset description (testable without a Linux kernel).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandlockRulesetPlan {
    pub abi: u32,
    pub handled_access_fs: u64,
    pub handled_access_net: u64,
    pub rules: Vec<LandlockPathRule>,
    pub deny_read_paths: Vec<String>,
    pub network_restricted: bool,
}

impl LandlockRulesetPlan {
    pub fn rule(&self, path: &str) -> Option<u64> {
        self.rules
            .iter()
            .find(|rule| rule.path == path)
            .map(|rule| rule.access)
    }
}

/// Build the Landlock policy for a sandbox policy without touching the host
/// filesystem's inode state (only lexical validation/normalization).
pub fn build_landlock_ruleset(
    policy: &SandboxPolicy,
    abi: u32,
) -> Result<LandlockRulesetPlan, SandboxError> {
    if abi == 0 {
        return Err(SandboxError::SandboxUnavailable(
            "landlock ABI is unavailable".into(),
        ));
    }
    let (workspace, _cwd) = resolve_plan_paths(policy)?;
    if !policy.share_network && abi < 4 {
        return Err(SandboxError::SandboxUnavailable(format!(
            "landlock network restriction requires ABI v4 (kernel reports v{abi})"
        )));
    }
    let handled_access_fs = fs_access_for_abi(abi);
    let (handled_access_net, network_restricted) = if policy.share_network {
        (0, false)
    } else {
        (
            LANDLOCK_ACCESS_NET_BIND_TCP | LANDLOCK_ACCESS_NET_CONNECT_TCP,
            true,
        )
    };

    let mut deny_read_paths = Vec::new();
    for value in &policy.deny_read_paths {
        deny_read_paths.push(normalize_mount_path(value, "deny_read_paths entry")?);
    }
    deny_read_paths.sort();
    deny_read_paths.dedup();

    let read_access = handled_access_fs
        & (LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR);
    let workspace_canon = std::fs::canonicalize(&workspace)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| workspace.clone());
    let mut rules = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for value in &policy.system_paths {
        let normalized = normalize_mount_path(value, "system path")?;
        if is_contained(&workspace, &normalized) || !seen.insert(normalized.clone()) {
            continue;
        }
        rules.push(LandlockPathRule {
            path: normalized,
            access: read_access,
        });
    }
    for device in SAFE_DEVICE_PATHS {
        if seen.insert((*device).to_string()) {
            rules.push(LandlockPathRule {
                path: (*device).to_string(),
                access: LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_WRITE_FILE,
            });
        }
    }
    for file in SAFE_KERNEL_FILES {
        if seen.insert((*file).to_string()) {
            rules.push(LandlockPathRule {
                path: (*file).to_string(),
                access: LANDLOCK_ACCESS_FS_READ_FILE,
            });
        }
    }
    // Landlock cannot mount a private tmpfs; granting host `/tmp` would expose
    // host paths outside the workspace, so tmpfs paths are not allow-listed.
    match &policy.write_allowlist {
        None => {
            if seen.insert(workspace.clone()) {
                rules.push(LandlockPathRule {
                    path: workspace,
                    access: handled_access_fs,
                });
            }
        }
        Some(allowlist) => {
            if seen.insert(workspace.clone()) {
                rules.push(LandlockPathRule {
                    path: workspace.clone(),
                    access: read_access,
                });
            }
            let mut seen_write = BTreeSet::new();
            for value in allowlist {
                let normalized = normalize_mount_path(value, "write allowlist path")?;
                if !is_contained(&workspace, &normalized) {
                    return Err(SandboxError::PathEscape(format!(
                        "write allowlist path escapes workspace: {normalized}"
                    )));
                }
                // Follow symlinks before granting access: a workspace symlink
                // pointing outside must not widen the Landlock ruleset.
                let checked = match std::fs::canonicalize(&normalized) {
                    Ok(canon) => {
                        let canon_text = canon.to_string_lossy().to_string();
                        if !is_contained(&workspace_canon, &canon_text) {
                            return Err(SandboxError::PathEscape(format!(
                                "write allowlist path escapes workspace through a symlink: \
                                 {normalized} -> {canon_text}"
                            )));
                        }
                        canon_text
                    }
                    Err(_) => normalized,
                };
                if seen_write.insert(checked.clone()) {
                    rules.push(LandlockPathRule {
                        path: checked,
                        access: handled_access_fs,
                    });
                }
            }
        }
    }
    Ok(LandlockRulesetPlan {
        abi,
        handled_access_fs,
        handled_access_net,
        rules,
        deny_read_paths,
        network_restricted,
    })
}

/// Result of probing Landlock support and the kernel ABI version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LandlockProbe {
    pub available: bool,
    pub abi: Option<u32>,
    pub reason: Option<String>,
}

/// Query the Landlock ABI version with the version-only create call.
pub fn probe_landlock() -> LandlockProbe {
    #[cfg(target_os = "linux")]
    {
        let res = unsafe {
            libc::syscall(
                SYS_LANDLOCK_CREATE_RULESET,
                std::ptr::null::<libc::c_void>(),
                0usize,
                LANDLOCK_CREATE_RULESET_VERSION,
            )
        };
        if res > 0 {
            LandlockProbe {
                available: true,
                abi: Some(res as u32),
                reason: None,
            }
        } else {
            let err = last_errno();
            LandlockProbe {
                available: false,
                abi: None,
                reason: Some(format!(
                    "landlock is unavailable on this kernel (errno {err}: {})",
                    std::io::Error::from_raw_os_error(err)
                )),
            }
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        LandlockProbe {
            available: false,
            abi: None,
            reason: Some(format!(
                "landlock requires Linux (host platform: {})",
                std::env::consts::OS
            )),
        }
    }
}
