//! Optional cgroup v2 memory/pids limits.
//!
//! Limits are written from the child before `exec` into a dedicated,
//! writable cgroup v2 directory (`OMNICODE_SANDBOX_CGROUP_ROOT` overrides the
//! default `/sys/fs/cgroup`). Unprivileged hosts usually cannot write the
//! root cgroup, so the probe reports unavailable and a configured limit falls
//! back (auto) or refuses (required) rather than being silently ignored.

use std::ffi::CString;
use std::path::{Path, PathBuf};

use super::sys::last_errno;
use crate::types::{CgroupLimits, SandboxError};

pub const CGROUP_ROOT_ENV: &str = "OMNICODE_SANDBOX_CGROUP_ROOT";
pub const DEFAULT_CGROUP_ROOT: &str = "/sys/fs/cgroup";

/// cgroup v2 availability facts for one root directory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CgroupAvailability {
    pub root: String,
    pub memory: bool,
    pub pids: bool,
    pub writable: bool,
    pub reason: Option<String>,
}

impl CgroupAvailability {
    /// Check whether `limits` can be enforced at this root.
    pub fn supports(&self, limits: &CgroupLimits) -> Result<(), String> {
        let mut missing = Vec::new();
        if limits.memory_bytes.is_some() && !self.memory {
            missing.push("memory");
        }
        if limits.pids_max.is_some() && !self.pids {
            missing.push("pids");
        }
        if !missing.is_empty() {
            return Err(format!(
                "cgroup v2 controller(s) {} are not available at {}",
                missing.join(" + "),
                self.root
            ));
        }
        if !self.writable {
            return Err(self
                .reason
                .clone()
                .unwrap_or_else(|| format!("cgroup v2 directory {} is not writable", self.root)));
        }
        Ok(())
    }
}

fn is_writable(path: &Path) -> bool {
    std::fs::OpenOptions::new().write(true).open(path).is_ok()
}

/// Inspect one cgroup v2 directory (used by the probe and tests).
pub fn cgroup_availability_at(root: &Path) -> CgroupAvailability {
    let root_string = root.to_string_lossy().to_string();
    let controllers = std::fs::read_to_string(root.join("cgroup.controllers")).unwrap_or_default();
    let controllers: Vec<&str> = controllers.split_whitespace().collect();
    let memory_file = root.join("memory.max");
    let pids_file = root.join("pids.max");
    let procs_file = root.join("cgroup.procs");
    let memory = memory_file.is_file() || controllers.contains(&"memory");
    let pids = pids_file.is_file() || controllers.contains(&"pids");
    let memory_ok = !memory_file.is_file() || is_writable(&memory_file);
    let pids_ok = !pids_file.is_file() || is_writable(&pids_file);
    let procs_ok = if procs_file.is_file() {
        is_writable(&procs_file)
    } else {
        is_writable(root)
    };
    let writable = memory_ok && pids_ok && procs_ok;
    let reason = if !writable {
        Some(format!(
            "cgroup v2 directory {root_string} is not writable by this user"
        ))
    } else {
        None
    };
    CgroupAvailability {
        root: root_string,
        memory,
        pids,
        writable,
        reason,
    }
}

/// Probe the configured (or default) cgroup v2 root.
pub fn probe_cgroup() -> CgroupAvailability {
    if !cfg!(target_os = "linux") {
        return CgroupAvailability {
            root: String::new(),
            memory: false,
            pids: false,
            writable: false,
            reason: Some(format!(
                "cgroup v2 requires Linux (host platform: {})",
                std::env::consts::OS
            )),
        };
    }
    let root = std::env::var_os(CGROUP_ROOT_ENV)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_CGROUP_ROOT));
    cgroup_availability_at(&root)
}

/// Prebuilt cgroup limit writes (paths and values allocated before `fork`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PreparedCgroup {
    pub root: String,
    memory: Option<(CString, CString)>,
    pids: Option<(CString, CString)>,
    procs: CString,
}

fn cstring(value: impl AsRef<str>) -> Result<CString, SandboxError> {
    CString::new(value.as_ref())
        .map_err(|_| SandboxError::InvalidRequest("cgroup path/value contains NUL".into()))
}

impl PreparedCgroup {
    /// Prepare limit writes; returns `Ok(None)` when no limits are configured.
    pub fn prepare(
        limits: &CgroupLimits,
        availability: &CgroupAvailability,
    ) -> Result<Option<Self>, SandboxError> {
        if limits.is_empty() {
            return Ok(None);
        }
        availability
            .supports(limits)
            .map_err(SandboxError::SandboxUnavailable)?;
        let root = PathBuf::from(&availability.root);
        let memory = limits
            .memory_bytes
            .map(|bytes| {
                Ok((
                    cstring(root.join("memory.max").to_string_lossy())?,
                    cstring(bytes.to_string())?,
                ))
            })
            .transpose()?;
        let pids = limits
            .pids_max
            .map(|max| {
                Ok((
                    cstring(root.join("pids.max").to_string_lossy())?,
                    cstring(max.to_string())?,
                ))
            })
            .transpose()?;
        let procs = cstring(root.join("cgroup.procs").to_string_lossy())?;
        Ok(Some(Self {
            root: availability.root.clone(),
            memory,
            pids,
            procs,
        }))
    }

    /// Apply the limits and move the current process into the cgroup.
    /// Returns a raw errno on failure and performs no heap allocation.
    pub fn apply_raw(&self) -> Result<(), i32> {
        #[cfg(target_os = "linux")]
        {
            if let Some((path, value)) = &self.memory {
                write_file_raw(path, value.as_bytes())?;
            }
            if let Some((path, value)) = &self.pids {
                write_file_raw(path, value.as_bytes())?;
            }
            let pid = unsafe { libc::getpid() } as u64;
            let mut digits = [0u8; 20];
            let mut idx = digits.len();
            let mut remaining = pid;
            if remaining == 0 {
                idx -= 1;
                digits[idx] = b'0';
            }
            while remaining > 0 {
                idx -= 1;
                digits[idx] = b'0' + (remaining % 10) as u8;
                remaining /= 10;
            }
            let mut line = [0u8; 21];
            line[..digits.len() - idx].copy_from_slice(&digits[idx..]);
            line[digits.len() - idx] = b'\n';
            write_file_raw(&self.procs, &line[..digits.len() - idx + 1])
        }
        #[cfg(not(target_os = "linux"))]
        {
            Err(libc::ENOSYS)
        }
    }
}

#[cfg(target_os = "linux")]
fn write_file_raw(path: &CString, bytes: &[u8]) -> Result<(), i32> {
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_WRONLY | libc::O_CLOEXEC) };
    if fd < 0 {
        return Err(last_errno());
    }
    let mut written = 0usize;
    while written < bytes.len() {
        let res = unsafe {
            libc::write(
                fd,
                bytes[written..].as_ptr() as *const libc::c_void,
                bytes.len() - written,
            )
        };
        if res < 0 {
            let err = last_errno();
            unsafe { libc::close(fd) };
            return Err(err);
        }
        if res == 0 {
            unsafe { libc::close(fd) };
            return Err(libc::EIO);
        }
        written += res as usize;
    }
    unsafe { libc::close(fd) };
    Ok(())
}
