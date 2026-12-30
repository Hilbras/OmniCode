//! Probe-gated real Linux enforcement tests (spec 0031a): Landlock
//! filesystem/deny-read/network enforcement and seccomp syscall denial.
//! Each test skips cleanly with a printed note when the kernel lacks support.

use std::os::unix::process::CommandExt;
use std::process::Command;

use omnicode_sandbox::linux::landlock::{
    LANDLOCK_ACCESS_FS_READ_FILE, build_landlock_ruleset, probe_landlock,
};
use omnicode_sandbox::linux::seccomp::{SeccompArch, probe_seccomp};
use omnicode_sandbox::{
    SandboxLaunch, SandboxPolicy, build_bwrap_landlock_plan, build_landlock_plan, probe_bwrap,
};

fn spawn_with_launch(command: &mut Command, launch: SandboxLaunch) -> std::process::Output {
    // SAFETY: apply_raw performs only raw syscalls/libc on preallocated data.
    unsafe {
        command.pre_exec(move || {
            launch
                .apply_raw()
                .map_err(std::io::Error::from_raw_os_error)
        });
    }
    command.output().expect("spawn sandboxed command")
}

#[test]
fn landlock_enforces_read_write_and_deny_read() {
    let probe = probe_landlock();
    let Some(abi) = probe.abi.filter(|_| probe.available) else {
        eprintln!("skipping landlock enforcement: {:?}", probe.reason);
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let secret = dir.path().join("secret.txt");
    let allowed = dir.path().join("allowed.txt");
    let sub = dir.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(&secret, "SECRET").unwrap();
    std::fs::write(&allowed, "ALLOWED").unwrap();
    let outside_file = outside.path().join("escaped.txt");

    let mut policy = SandboxPolicy::new(&ws, &ws);
    policy.share_network = true;
    policy.tmpfs_paths.clear();
    policy.deny_read_paths = vec![secret.to_string_lossy().to_string()];
    let plan = build_landlock_plan("true", "/bin/sh", &policy, abi, None).unwrap();
    let launch = *plan.linux.expect("landlock launch");
    let script = format!(
        "cat allowed.txt; \
         cat secret.txt && echo SECRET_READ || echo SECRET_DENIED; \
         echo NEW > allowed.txt && cat allowed.txt; \
         echo SUB > sub/new.txt && cat sub/new.txt; \
         touch {} && echo OUTSIDE_WRITE || echo OUTSIDE_DENIED; \
         cat /etc/passwd >/dev/null && echo ETC_READ || echo ETC_DENIED; \
         touch /etc/omnicode-landlock-test && echo ETC_WRITE || echo ETC_RO",
        outside_file.display()
    );
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c").arg(&script).current_dir(&ws);
    let output = spawn_with_launch(&mut cmd, launch);
    let text = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "script failed: stdout={text} stderr={stderr}"
    );
    assert!(text.contains("ALLOWED"), "{text}");
    assert!(text.contains("SECRET_DENIED"), "{text}");
    assert!(!text.contains("SECRET_READ"), "{text}");
    assert!(text.contains("NEW"), "{text}");
    assert!(text.contains("SUB"), "{text}");
    assert!(text.contains("OUTSIDE_DENIED"), "{text}");
    assert!(!outside_file.exists());
    assert!(text.contains("ETC_READ"), "{text}");
    assert!(text.contains("ETC_RO"), "{text}");
    assert!(!std::path::Path::new("/etc/omnicode-landlock-test").exists());

    // The prepared ruleset must not include the denied path.
    let ruleset = build_landlock_ruleset(&policy, abi).unwrap();
    let launch = SandboxLaunch::from_landlock_plan(&ruleset).unwrap();
    let prepared = launch.landlock.unwrap();
    assert!(
        prepared
            .rules
            .iter()
            .all(|rule| { !rule.path.to_string_lossy().ends_with("secret.txt") })
    );
    assert!(prepared.rules.iter().any(|rule| {
        rule.path.to_string_lossy().ends_with("allowed.txt")
            && rule.access & LANDLOCK_ACCESS_FS_READ_FILE != 0
    }));
}

#[test]
fn landlock_denies_tcp_connect_unless_network_shared() {
    let probe = probe_landlock();
    let Some(abi) = probe.abi.filter(|_| probe.available) else {
        eprintln!("skipping landlock network enforcement: {:?}", probe.reason);
        return;
    };
    if abi < 4 {
        eprintln!("skipping landlock network test: ABI v{abi} < 4");
        return;
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let script = format!("exec 3<>/dev/tcp/127.0.0.1/{port} && echo CONNECTED || echo DENIED");

    let mut policy = SandboxPolicy::new(&ws, &ws);
    policy.tmpfs_paths.clear();
    policy.share_network = false;
    let plan = build_landlock_plan(&script, "/bin/bash", &policy, abi, None).unwrap();
    let mut cmd = Command::new("/bin/bash");
    cmd.arg("-c").arg(&script).current_dir(&ws);
    let output = spawn_with_launch(&mut cmd, *plan.linux.unwrap());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("DENIED"), "expected TCP denial: {text}");
    assert!(!text.contains("CONNECTED"), "{text}");

    policy.share_network = true;
    let plan = build_landlock_plan(&script, "/bin/bash", &policy, abi, None).unwrap();
    let mut cmd = Command::new("/bin/bash");
    cmd.arg("-c").arg(&script).current_dir(&ws);
    let output = spawn_with_launch(&mut cmd, *plan.linux.unwrap());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("CONNECTED"), "expected TCP allow: {text}");
}

#[test]
fn seccomp_denies_privileged_syscalls_and_runs_normal_commands() {
    if !probe_seccomp().available {
        eprintln!("skipping seccomp enforcement: probe reports unavailable");
        return;
    }
    let Some(arch) = SeccompArch::current() else {
        eprintln!("skipping seccomp enforcement: unsupported architecture");
        return;
    };
    let launch = SandboxLaunch::from_seccomp(arch);
    let mut cmd = Command::new("/bin/sh");
    cmd.arg("-c").arg("printf ok");
    let output = spawn_with_launch(&mut cmd, launch.clone());
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "ok");

    let python = Command::new("python3").arg("--version").output();
    if python.is_err() {
        eprintln!("skipping seccomp syscall probe: python3 not available");
        return;
    }
    let code = "import ctypes\n\
                libc=ctypes.CDLL(None, use_errno=True)\n\
                r=libc.ptrace(0,0,0,0)\n\
                e=ctypes.get_errno()\n\
                u=libc.unshare(0x10000000)\n\
                e2=ctypes.get_errno()\n\
                print(r,e,u,e2)";
    let mut cmd = Command::new("python3");
    cmd.arg("-c").arg(code);
    let output = spawn_with_launch(&mut cmd, launch);
    let text = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "python failed: {stderr}");
    assert!(
        text.trim().contains("-1 1 -1 1"),
        "expected ptrace/unshare EPERM, got {text}"
    );
}

#[test]
fn bwrap_landlock_composed_enforces_deny_read_and_workspace_write() {
    let bwrap = probe_bwrap(5_000);
    let probe = probe_landlock();
    let Some(abi) = probe.abi.filter(|_| probe.available && bwrap.available) else {
        eprintln!(
            "skipping bwrap+landlock enforcement: bwrap={:?} landlock={:?}",
            bwrap.reason, probe.reason
        );
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let secret = dir.path().join("secret.txt");
    let allowed = dir.path().join("allowed.txt");
    let sub = dir.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(&secret, "SECRET").unwrap();
    std::fs::write(&allowed, "ALLOWED").unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("escaped.txt");

    let mut policy = SandboxPolicy::new(&ws, &ws);
    policy.share_network = false;
    policy.deny_read_paths = vec![secret.to_string_lossy().to_string()];
    let script = format!(
        "cat allowed.txt && echo ALLOWED_OK || echo ALLOWED_FAIL;          cat secret.txt && echo SECRET_READ || echo SECRET_DENIED;          echo SUB > sub/new.txt && cat sub/new.txt || echo SUB_FAIL;          touch {} && echo OUTSIDE_WRITE || echo OUTSIDE_DENIED",
        outside_file.display()
    );
    let plan = build_bwrap_landlock_plan(&script, "/bin/sh", &policy, abi, None).unwrap();
    let mut cmd = Command::new(&plan.command);
    cmd.args(&plan.args).current_dir(&plan.cwd);
    let output = match plan.linux {
        Some(launch) => spawn_with_launch(&mut cmd, *launch),
        None => cmd.output().expect("spawn composed sandbox"),
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "bwrap+landlock failed: stdout={text} stderr={stderr}"
    );
    assert!(text.contains("ALLOWED_OK"), "{text} / {stderr}");
    assert!(text.contains("SECRET_DENIED"), "{text} / {stderr}");
    assert!(!text.contains("SECRET_READ"), "{text}");
    assert!(text.contains("SUB"), "{text} / {stderr}");
    assert!(text.contains("OUTSIDE_DENIED"), "{text} / {stderr}");
    assert!(!outside_file.exists());
    assert!(sub.join("new.txt").exists());
}
