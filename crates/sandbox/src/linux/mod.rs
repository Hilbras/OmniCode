//! Linux sandbox primitives: Landlock, seccomp-bpf and cgroup v2.

pub mod cgroup;
pub mod helper;
pub mod landlock;
pub mod landlock_apply;
pub mod launch;
pub mod plan;
pub mod seccomp;
pub mod spec;
pub(crate) mod sys;

pub use crate::probe::{SandboxProbe, probe_linux};
pub use cgroup::{
    CGROUP_ROOT_ENV, CgroupAvailability, PreparedCgroup, cgroup_availability_at, probe_cgroup,
};
pub use helper::{HELPER_BINARY, HELPER_ENV, resolve_helper_path};
pub use landlock::{
    LandlockPathRule, LandlockProbe, LandlockRulesetPlan, build_landlock_ruleset,
    fs_access_for_abi, probe_landlock,
};
pub use landlock_apply::{PreparedLandlock, PreparedPathRule};
pub use launch::SandboxLaunch;
pub use plan::{build_bwrap_landlock_plan, build_landlock_plan, build_seccomp_plan};
pub use seccomp::{BpfInsn, PreparedSeccomp, SeccompArch, build_seccomp_filter, probe_seccomp};
pub use spec::{decode_hex, decode_prepared_landlock, encode_hex, encode_prepared_landlock};
