//! Linux sandbox launch payload and kernel probes.

use crate::types::{CgroupLimits, SandboxError};

use super::cgroup::{CgroupAvailability, PreparedCgroup};
use super::landlock::LandlockRulesetPlan;
use super::landlock_apply::PreparedLandlock;
use super::seccomp::{PreparedSeccomp, SeccompArch};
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
