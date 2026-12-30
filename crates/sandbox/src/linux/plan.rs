//! Plan builders for the Linux-only backends: `landlock`, `seccomp` and the
//! composed `bwrap+landlock`.

use super::cgroup::CgroupAvailability;
use super::landlock::build_landlock_ruleset;
use super::landlock_apply::PreparedLandlock;
use super::launch::SandboxLaunch;
use super::seccomp::SeccompArch;
use crate::bwrap::build_bwrap_args_with;
use crate::command::{plan_cwd, shell_argv};
use crate::types::{SandboxError, SandboxPlan, SandboxPolicy};

fn attach_plan_cgroup(
    mut launch: SandboxLaunch,
    policy: &SandboxPolicy,
    availability: Option<&CgroupAvailability>,
) -> Result<SandboxLaunch, SandboxError> {
    if policy.cgroup_limits.is_empty() {
        return Ok(launch);
    }
    let availability = availability.ok_or_else(|| {
        SandboxError::SandboxUnavailable(
            "cgroup limits requested but no cgroup availability was probed".into(),
        )
    })?;
    launch.attach_cgroup(&policy.cgroup_limits, availability)?;
    Ok(launch)
}

/// Build a Landlock-only plan: the shell runs directly with Landlock applied
/// in `pre_exec` (filesystem allow-list + TCP network denial unless shared).
pub fn build_landlock_plan(
    command_line: &str,
    shell_path: &str,
    policy: &SandboxPolicy,
    abi: u32,
    cgroup_availability: Option<&CgroupAvailability>,
) -> Result<SandboxPlan, SandboxError> {
    let mut argv = shell_argv(command_line, shell_path)?;
    let command = argv.remove(0);
    let cwd = plan_cwd(policy)?;
    let ruleset = build_landlock_ruleset(policy, abi)?;
    let launch = SandboxLaunch::from_landlock_plan(&ruleset)?;
    let launch = attach_plan_cgroup(launch, policy, cgroup_availability)?;
    Ok(SandboxPlan {
        backend: "landlock",
        command,
        args: argv,
        cwd,
        linux: Some(Box::new(launch)),
        windows: None,
    })
}

/// Build a seccomp-only plan: dangerous syscalls return `EPERM`; filesystem
/// and network isolation are not provided (use `landlock` for those).
pub fn build_seccomp_plan(
    command_line: &str,
    shell_path: &str,
    policy: &SandboxPolicy,
    cgroup_availability: Option<&CgroupAvailability>,
) -> Result<SandboxPlan, SandboxError> {
    let mut argv = shell_argv(command_line, shell_path)?;
    let command = argv.remove(0);
    let cwd = plan_cwd(policy)?;
    if !policy.deny_read_paths.is_empty() {
        return Err(SandboxError::UnsupportedOperation(
            "seccomp cannot enforce deny_read_paths; use the landlock or bwrap+landlock backend"
                .into(),
        ));
    }
    let arch = SeccompArch::current().ok_or_else(|| {
        SandboxError::SandboxUnavailable(format!(
            "seccomp filter builder does not support architecture {}",
            std::env::consts::ARCH
        ))
    })?;
    let launch = SandboxLaunch::from_seccomp(arch);
    let launch = attach_plan_cgroup(launch, policy, cgroup_availability)?;
    Ok(SandboxPlan {
        backend: "seccomp",
        command,
        args: argv,
        cwd,
        linux: Some(Box::new(launch)),
        windows: None,
    })
}

/// Build the composed `bwrap+landlock` plan: bubblewrap provides namespaces
/// and private `/tmp`, then `omnicode-sandbox-exec` (bound read-only into the
/// sandbox) applies the Landlock ruleset after namespace setup and `exec`s the
/// shell. Landlock cannot be applied before `bwrap`: once restricted, mount
/// propagation/namespace setup returns `EPERM`.
pub fn build_bwrap_landlock_plan(
    command_line: &str,
    shell_path: &str,
    policy: &SandboxPolicy,
    abi: u32,
    cgroup_availability: Option<&CgroupAvailability>,
) -> Result<SandboxPlan, SandboxError> {
    let argv = shell_argv(command_line, shell_path)?;
    let cwd = plan_cwd(policy)?;
    let helper = super::helper::resolve_helper_path().ok_or_else(|| {
        SandboxError::SandboxUnavailable(
            "bwrap+landlock requires the omnicode-sandbox-exec helper binary (not found next to \
             the current executable, in its parent, in PATH, or via OMNICODE_SANDBOX_HELPER)"
                .into(),
        )
    })?;
    let helper = std::fs::canonicalize(&helper).map_err(|err| {
        SandboxError::SandboxUnavailable(format!(
            "sandbox helper path {} is not resolvable: {err}",
            helper.display()
        ))
    })?;
    let helper = helper.to_string_lossy().to_string();
    if helper.is_empty() || helper.contains('\0') || helper.contains('\n') || helper.contains('\r')
    {
        return Err(SandboxError::InvalidRequest(
            "sandbox helper path must not contain NUL or newline characters".into(),
        ));
    }
    let mut ruleset = build_landlock_ruleset(policy, abi)?;
    // Read access to the sandbox's own /proc mount (opened by the helper after
    // bubblewrap mounts it) plus safe device nodes already added by the builder.
    let proc_rule = crate::linux::landlock::LandlockPathRule {
        path: "/proc".to_string(),
        access: crate::linux::landlock::LANDLOCK_ACCESS_FS_EXECUTE
            | crate::linux::landlock::LANDLOCK_ACCESS_FS_READ_FILE
            | crate::linux::landlock::LANDLOCK_ACCESS_FS_READ_DIR,
    };
    if !ruleset
        .deny_read_paths
        .iter()
        .any(|deny| deny == "/proc" || crate::paths::is_contained("/proc", deny))
    {
        ruleset.rules.push(proc_rule);
    }
    let prepared = PreparedLandlock::from_plan(&ruleset)?;
    let payload = super::spec::encode_prepared_landlock(&prepared)?;
    let hex = super::spec::encode_hex(&payload);
    if hex.len() > 96 * 1024 {
        return Err(SandboxError::SandboxUnavailable(
            "bwrap+landlock ruleset is too large to pass to the helper".into(),
        ));
    }
    let mut args = build_bwrap_args_with(&argv, policy, true)?;
    if args.len() < 6 || args[args.len() - 4] != "--" {
        return Err(SandboxError::InvalidRequest(
            "unexpected bubblewrap argument layout".into(),
        ));
    }
    args.truncate(args.len() - 4);
    let sandbox_helper = super::helper::HELPER_SANDBOX_PATH;
    args.push("--ro-bind".into());
    args.push(helper);
    args.push(sandbox_helper.into());
    args.push("--".into());
    args.push(sandbox_helper.into());
    args.push("--spec".into());
    args.push(hex);
    args.push("--".into());
    args.extend(argv);
    let mut launch = SandboxLaunch::empty();
    if !policy.cgroup_limits.is_empty() {
        let availability = cgroup_availability.ok_or_else(|| {
            SandboxError::SandboxUnavailable(
                "cgroup limits requested but no cgroup availability was probed".into(),
            )
        })?;
        launch.attach_cgroup(&policy.cgroup_limits, availability)?;
    }
    Ok(SandboxPlan {
        backend: "bwrap+landlock",
        command: "bwrap".to_string(),
        args,
        cwd,
        linux: (!launch.is_empty()).then(|| Box::new(launch)),
        windows: None,
    })
}
