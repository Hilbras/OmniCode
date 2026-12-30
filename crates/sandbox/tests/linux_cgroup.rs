//! cgroup v2 availability and limit preparation (spec 0031a).

use omnicode_sandbox::linux::cgroup::cgroup_availability_at;
use omnicode_sandbox::{CgroupLimits, PreparedCgroup};

#[test]
fn cgroup_availability_and_limits_prepare() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("cgroup.controllers"), "memory pids\n").unwrap();
    std::fs::write(dir.path().join("memory.max"), "").unwrap();
    std::fs::write(dir.path().join("pids.max"), "").unwrap();
    std::fs::write(dir.path().join("cgroup.procs"), "").unwrap();
    let availability = cgroup_availability_at(dir.path());
    assert!(availability.memory && availability.pids && availability.writable);
    let limits = CgroupLimits {
        memory_bytes: Some(4 * 1024 * 1024),
        pids_max: Some(32),
    };
    let prepared = PreparedCgroup::prepare(&limits, &availability).unwrap();
    assert!(prepared.is_some());

    let partial = tempfile::tempdir().unwrap();
    std::fs::write(partial.path().join("cgroup.controllers"), "memory\n").unwrap();
    std::fs::write(partial.path().join("memory.max"), "").unwrap();
    std::fs::write(partial.path().join("cgroup.procs"), "").unwrap();
    let availability = cgroup_availability_at(partial.path());
    assert!(!availability.pids);
    let err = availability.supports(&limits).unwrap_err();
    assert!(err.contains("pids"), "{err}");
    let empty = CgroupLimits::default();
    assert!(availability.supports(&empty).is_ok());
}

#[test]
fn cgroup_limits_are_written_in_child_pre_exec() {
    use std::os::unix::process::CommandExt;
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("cgroup.controllers"), "memory pids\n").unwrap();
    std::fs::write(dir.path().join("memory.max"), "").unwrap();
    std::fs::write(dir.path().join("pids.max"), "").unwrap();
    std::fs::write(dir.path().join("cgroup.procs"), "").unwrap();
    let availability = cgroup_availability_at(dir.path());
    let limits = CgroupLimits {
        memory_bytes: Some(1024 * 1024),
        pids_max: Some(12),
    };
    let launch = omnicode_sandbox::SandboxLaunch::empty()
        .with_cgroup(&limits, &availability)
        .unwrap();
    let mut command = std::process::Command::new("/bin/sh");
    command.arg("-c").arg("exit 0");
    // SAFETY: apply_raw performs only raw syscalls/libc on preallocated data.
    unsafe {
        command.pre_exec(move || {
            launch
                .apply_raw()
                .map_err(std::io::Error::from_raw_os_error)
        });
    }
    let child = command.spawn().unwrap();
    let pid = child.id();
    let status = child.wait_with_output().unwrap();
    assert!(status.status.success());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("memory.max")).unwrap(),
        "1048576"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("pids.max")).unwrap(),
        "12"
    );
    assert_eq!(
        std::fs::read_to_string(dir.path().join("cgroup.procs")).unwrap(),
        format!("{pid}\n")
    );
}
