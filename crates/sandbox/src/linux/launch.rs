//! Linux sandbox launch payload and kernel probes.

use crate::probe::probe_bwrap;
use crate::types::{CgroupLimits, SandboxAvailability, SandboxError};

use super::cgroup::{CgroupAvailability, PreparedCgroup, probe_cgroup};
use super::helper::resolve_helper_path;
use super::landlock::{LandlockProbe, LandlockRulesetPlan, probe_landlock};
use super::landlock_apply::PreparedLandlock;
use super::seccomp::{PreparedSeccomp, SeccompArch, probe_seccomp};
use super::sys::set_no_new_privs_raw;

/// Prebuilt enforcement applied in the child before `exec`. All data is
/// allocated before `fork`; `apply_raw` only calls raw syscalls/libc.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxLaunch {
    pub landlock: Option<PreparedLandlock>,
    pub seccomp: Option<PreparedSeccomp>,
    pub cgroup: Option<PreparedCgroup>,
    pub no_new_privs: bool,
}

impl Default for SandboxLaunch {
    fn default() -> Self {
        Self::empty()
    }
}

impl SandboxLaunch {
    pub fn empty() -> Self {
        Self {
            landlock: None,
            seccomp: None,
            cgroup: None,
            no_new_privs: false,
        }
    }

    pub fn from_landlock_plan(plan: &LandlockRulesetPlan) -> Result<Self, SandboxError> {
        let landlock = PreparedLandlock::from_plan(plan)?;
        Ok(Self {
            landlock: Some(landlock),
            seccomp: None,
            cgroup: None,
            no_new_privs: true,
        })
    }

    pub fn from_seccomp(arch: SeccompArch) -> Self {
        Self {
            landlock: None,
            seccomp: Some(PreparedSeccomp::new(arch)),
            cgroup: None,
            no_new_privs: true,
        }
    }

    pub fn with_cgroup(
        mut self,
        limits: &CgroupLimits,
        availability: &CgroupAvailability,
    ) -> Result<Self, SandboxError> {
        self.attach_cgroup(limits, availability)?;
        Ok(self)
    }

    pub fn attach_cgroup(
        &mut self,
        limits: &CgroupLimits,
        availability: &CgroupAvailability,
    ) -> Result<(), SandboxError> {
        self.cgroup = PreparedCgroup::prepare(limits, availability)?;
        if self.cgroup.is_some() {
            self.no_new_privs = true;
        }
        Ok(())
    }

    pub fn is_empty(&self) -> bool {
        self.landlock.is_none() && self.seccomp.is_none() && self.cgroup.is_none()
    }

    /// Apply this launch in the child process before `exec`.
    /// Returns a raw errno on failure and performs no heap allocation.
    pub fn apply_raw(&self) -> Result<(), i32> {
        if self.no_new_privs || self.landlock.is_some() || self.seccomp.is_some() {
            set_no_new_privs_raw()?;
        }
        // cgroup writes must happen before Landlock restricts filesystem access.
        if let Some(cgroup) = &self.cgroup {
            cgroup.apply_raw()?;
        }
        if let Some(landlock) = &self.landlock {
            landlock.apply_raw()?;
        }
        if let Some(seccomp) = &self.seccomp {
            seccomp.apply_raw()?;
        }
        Ok(())
    }
}

/// Kernel availability facts for every Linux backend and composition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxProbe {
    pub bwrap: SandboxAvailability,
    pub landlock: SandboxAvailability,
    pub landlock_abi: Option<u32>,
    pub seccomp: SandboxAvailability,
    pub cgroup: CgroupAvailability,
    /// Path to the `omnicode-sandbox-exec` helper used by `bwrap+landlock`.
    pub helper: Option<String>,
}

impl SandboxProbe {
    pub fn composed_availability(&self, backend: &str) -> Option<SandboxAvailability> {
        match backend {
            "bwrap" => Some(self.bwrap.clone()),
            "landlock" => Some(self.landlock.clone()),
            "seccomp" => Some(self.seccomp.clone()),
            "bwrap+landlock" => {
                let helper_available = self.helper.is_some();
                let available = self.bwrap.available && self.landlock.available && helper_available;
                let version = if available {
                    match (&self.bwrap.version, &self.landlock.version) {
                        (Some(bwrap), Some(landlock)) => {
                            Some(format!("bwrap {bwrap}, landlock {landlock}"))
                        }
                        (Some(bwrap), None) => Some(format!("bwrap {bwrap}")),
                        (None, Some(landlock)) => Some(format!("landlock {landlock}")),
                        (None, None) => None,
                    }
                } else {
                    None
                };
                let reason = if available {
                    None
                } else {
                    let bwrap_reason = self
                        .bwrap
                        .reason
                        .clone()
                        .unwrap_or_else(|| "unavailable".into());
                    let landlock_reason = self
                        .landlock
                        .reason
                        .clone()
                        .unwrap_or_else(|| "unavailable".into());
                    let helper_reason = if helper_available {
                        "available".to_string()
                    } else {
                        "omnicode-sandbox-exec helper binary not found".to_string()
                    };
                    Some(format!(
                        "bwrap+landlock requires both backends and the helper (bwrap: {bwrap_reason}; landlock: {landlock_reason}; helper: {helper_reason})"
                    ))
                };
                Some(SandboxAvailability::new(
                    "bwrap+landlock",
                    available,
                    version,
                    reason,
                ))
            }
            _ => None,
        }
    }

    pub fn supports_read_denial(&self, backend: &str) -> bool {
        matches!(backend, "landlock" | "bwrap+landlock")
    }
}

/// Probe bubblewrap, Landlock, seccomp and cgroup v2 on this kernel.
pub fn probe_linux(timeout_ms: u64) -> SandboxProbe {
    let bwrap = probe_bwrap(timeout_ms);
    let LandlockProbe {
        available,
        abi,
        reason,
    } = probe_landlock();
    let landlock = SandboxAvailability::new(
        "landlock",
        available,
        abi.map(|value| format!("abi {value}")),
        reason,
    );
    let seccomp = probe_seccomp();
    let cgroup = probe_cgroup();
    let helper = resolve_helper_path().map(|path| path.to_string_lossy().to_string());
    SandboxProbe {
        bwrap,
        landlock,
        landlock_abi: abi,
        seccomp,
        cgroup,
        helper,
    }
}
