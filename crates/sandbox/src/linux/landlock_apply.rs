//! Landlock prepared-rules expansion and in-child application.

use std::collections::BTreeMap;
use std::ffi::CString;
use std::path::Path;

use super::landlock::{
    LANDLOCK_FILE_ACCESS_MASK, LANDLOCK_RULE_PATH_BENEATH, LandlockPathRule, LandlockRulesetPlan,
    PARENT_DIR_ACCESS, SYS_LANDLOCK_ADD_RULE, SYS_LANDLOCK_CREATE_RULESET,
    SYS_LANDLOCK_RESTRICT_SELF,
};
use super::sys::{last_errno, set_no_new_privs_raw};
use crate::paths::is_contained;
use crate::types::SandboxError;

fn canonical_or_keep(path: &str) -> String {
    std::fs::canonicalize(path)
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| path.to_string())
}

fn expand_rule(
    path: &str,
    access: u64,
    denies: &[String],
    out: &mut Vec<LandlockPathRule>,
) -> Result<(), SandboxError> {
    if denies.iter().any(|deny| deny == path) {
        return Ok(());
    }
    let nested = denies
        .iter()
        .any(|deny| deny != path && is_contained(path, deny));
    if !nested {
        out.push(LandlockPathRule {
            path: path.to_string(),
            access,
        });
        return Ok(());
    }
    let meta = std::fs::symlink_metadata(path).map_err(|e| {
        SandboxError::SandboxUnavailable(format!("deny_read_paths cannot enumerate {path}: {e}"))
    })?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Ok(());
    }
    let parent_access = access & PARENT_DIR_ACCESS;
    if parent_access != 0 {
        out.push(LandlockPathRule {
            path: path.to_string(),
            access: parent_access,
        });
    }
    let entries = std::fs::read_dir(path).map_err(|e| {
        SandboxError::SandboxUnavailable(format!("deny_read_paths cannot enumerate {path}: {e}"))
    })?;
    let mut children: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path().to_string_lossy().to_string())
        .collect();
    children.sort();
    for child in children {
        let Ok(child_meta) = std::fs::symlink_metadata(&child) else {
            continue;
        };
        // Never follow symlinks while granting child rules: the target could
        // live outside the sandbox root.
        if child_meta.file_type().is_symlink() {
            continue;
        }
        expand_rule(&child, access, denies, out)?;
    }
    Ok(())
}

/// One prepared path rule ready to be applied in the child process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedPathRule {
    pub path: CString,
    pub access: u64,
}

/// Prebuilt Landlock state applied before `exec` (allocation-free).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedLandlock {
    pub attr_size: u32,
    pub handled_access_fs: u64,
    pub handled_access_net: u64,
    pub rules: Vec<PreparedPathRule>,
}

impl PreparedLandlock {
    /// Expand deny-read rules against existing paths and prebuild C strings.
    pub fn from_plan(plan: &LandlockRulesetPlan) -> Result<Self, SandboxError> {
        let denies: Vec<String> = plan
            .deny_read_paths
            .iter()
            .map(|deny| canonical_or_keep(deny))
            .collect();
        let mut expanded: Vec<LandlockPathRule> = Vec::new();
        for rule in &plan.rules {
            // `/proc/self/*` paths must be opened in the child (pre_exec): the
            // parent would resolve them to its own pid, not the child's.
            if rule.path.starts_with("/proc/self/") {
                if !denies
                    .iter()
                    .any(|deny| deny == &rule.path || is_contained(&rule.path, deny))
                {
                    expanded.push(LandlockPathRule {
                        path: rule.path.clone(),
                        access: rule.access & plan.handled_access_fs,
                    });
                }
                continue;
            }
            let canonical = match std::fs::canonicalize(&rule.path) {
                Ok(path) => path.to_string_lossy().to_string(),
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
                Err(err) => {
                    return Err(SandboxError::SandboxUnavailable(format!(
                        "landlock cannot resolve rule path {}: {err}",
                        rule.path
                    )));
                }
            };
            let access = rule.access & plan.handled_access_fs;
            if !denies.iter().any(|deny| is_contained(&canonical, deny)) {
                expanded.push(LandlockPathRule {
                    path: canonical,
                    access,
                });
            } else {
                expand_rule(&canonical, access, &denies, &mut expanded)?;
            }
        }
        // Merge duplicate canonical paths (e.g. /bin -> /usr/bin, /lib -> /usr/lib).
        let mut merged: BTreeMap<String, u64> = BTreeMap::new();
        for rule in expanded {
            *merged.entry(rule.path).or_insert(0) |= rule.access;
        }
        let mut rules = Vec::new();
        for (path, access) in merged {
            let Ok(meta) = std::fs::metadata(Path::new(&path)) else {
                continue;
            };
            let mut access = access & plan.handled_access_fs;
            if !meta.is_dir() {
                access &= LANDLOCK_FILE_ACCESS_MASK;
            }
            if access == 0 {
                continue;
            }
            let c_path = CString::new(path.clone()).map_err(|_| {
                SandboxError::InvalidRequest("landlock rule path contains NUL".into())
            })?;
            rules.push(PreparedPathRule {
                path: c_path,
                access,
            });
        }
        Ok(Self {
            attr_size: if plan.abi >= 4 { 16 } else { 8 },
            handled_access_fs: plan.handled_access_fs,
            handled_access_net: plan.handled_access_net,
            rules,
        })
    }

    /// Apply this ruleset to the current process (call from `pre_exec`).
    /// Returns a raw errno on failure and performs no heap allocation.
    pub fn apply_raw(&self) -> Result<(), i32> {
        #[cfg(target_os = "linux")]
        {
            if self.handled_access_fs == 0 && self.handled_access_net == 0 {
                return Ok(());
            }
            #[repr(C)]
            struct RulesetAttr {
                handled_access_fs: u64,
                handled_access_net: u64,
            }
            let attr = RulesetAttr {
                handled_access_fs: self.handled_access_fs,
                handled_access_net: self.handled_access_net,
            };
            let fd = unsafe {
                libc::syscall(
                    SYS_LANDLOCK_CREATE_RULESET,
                    &attr as *const RulesetAttr as *const libc::c_void,
                    self.attr_size as usize,
                    0u32,
                )
            };
            if fd < 0 {
                return Err(last_errno());
            }
            let fd = fd as i32;
            for rule in &self.rules {
                #[repr(C)]
                struct PathBeneathAttr {
                    allowed_access: u64,
                    parent_fd: i32,
                }
                let pfd = unsafe { libc::open(rule.path.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
                if pfd < 0 {
                    let err = last_errno();
                    if err == libc::ENOENT || err == libc::ENOTDIR {
                        continue;
                    }
                    unsafe { libc::close(fd) };
                    return Err(err);
                }
                let attr = PathBeneathAttr {
                    allowed_access: rule.access,
                    parent_fd: pfd,
                };
                let res = unsafe {
                    libc::syscall(
                        SYS_LANDLOCK_ADD_RULE,
                        fd as libc::c_long,
                        LANDLOCK_RULE_PATH_BENEATH as libc::c_long,
                        &attr as *const PathBeneathAttr as *const libc::c_void,
                        0u32,
                    )
                };
                let err = if res < 0 { Some(last_errno()) } else { None };
                unsafe { libc::close(pfd) };
                if let Some(err) = err {
                    unsafe { libc::close(fd) };
                    return Err(err);
                }
            }
            if let Err(err) = set_no_new_privs_raw() {
                unsafe { libc::close(fd) };
                return Err(err);
            }
            let res =
                unsafe { libc::syscall(SYS_LANDLOCK_RESTRICT_SELF, fd as libc::c_long, 0u32) };
            let err = if res < 0 { Some(last_errno()) } else { None };
            unsafe { libc::close(fd) };
            match err {
                Some(err) => Err(err),
                None => Ok(()),
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(libc::ENOSYS)
        }
    }
}
