//! Pure Linux sandbox ruleset/filter builders and deny-read expansion (spec 0031a).

use omnicode_sandbox::linux::landlock::{
    LANDLOCK_ACCESS_FS_EXECUTE, LANDLOCK_ACCESS_FS_MAKE_REG, LANDLOCK_ACCESS_FS_READ_DIR,
    LANDLOCK_ACCESS_FS_READ_FILE, LANDLOCK_ACCESS_FS_REFER, LANDLOCK_ACCESS_FS_TRUNCATE,
    LANDLOCK_ACCESS_FS_WRITE_FILE, LANDLOCK_ACCESS_NET_BIND_TCP, LANDLOCK_ACCESS_NET_CONNECT_TCP,
    build_landlock_ruleset, fs_access_for_abi,
};
use omnicode_sandbox::linux::seccomp::{
    AUDIT_ARCH_AARCH64, AUDIT_ARCH_X86_64, PreparedSeccomp, SECCOMP_RET_ALLOW,
    SECCOMP_RET_ERRNO_EPERM, SeccompArch, build_seccomp_filter,
};
use omnicode_sandbox::{SandboxError, SandboxLaunch, SandboxPolicy};

fn policy(workspace: &str) -> SandboxPolicy {
    SandboxPolicy::new(workspace, workspace)
}

#[test]
fn landlock_ruleset_builder_covers_fs_and_network() {
    let p = policy("/ws");
    let plan = build_landlock_ruleset(&p, 4).unwrap();
    assert_eq!(plan.abi, 4);
    assert!(plan.network_restricted);
    assert_eq!(
        plan.handled_access_net,
        LANDLOCK_ACCESS_NET_BIND_TCP | LANDLOCK_ACCESS_NET_CONNECT_TCP
    );
    assert_eq!(
        plan.handled_access_fs & LANDLOCK_ACCESS_FS_REFER,
        LANDLOCK_ACCESS_FS_REFER
    );
    assert_eq!(
        plan.handled_access_fs & LANDLOCK_ACCESS_FS_TRUNCATE,
        LANDLOCK_ACCESS_FS_TRUNCATE
    );
    let ws = plan.rule("/ws").expect("workspace rule");
    assert_eq!(ws, plan.handled_access_fs);
    let usr = plan.rule("/usr").expect("system rule");
    assert_eq!(
        usr,
        LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR
    );
    assert_eq!(usr & LANDLOCK_ACCESS_FS_WRITE_FILE, 0);
    // Landlock cannot mount a private tmpfs, so host /tmp must not be allow-listed.
    assert!(plan.rule("/tmp").is_none());

    let mut shared = policy("/ws");
    shared.share_network = true;
    let plan = build_landlock_ruleset(&shared, 4).unwrap();
    assert_eq!(plan.handled_access_net, 0);
    assert!(!plan.network_restricted);

    // ABI gating: v2 adds REFER, v3 TRUNCATE, v5 IOCTL_DEV, network requires v4.
    assert_eq!(fs_access_for_abi(1) & LANDLOCK_ACCESS_FS_REFER, 0);
    assert_eq!(
        fs_access_for_abi(2) & LANDLOCK_ACCESS_FS_REFER,
        LANDLOCK_ACCESS_FS_REFER
    );
    assert_eq!(fs_access_for_abi(2) & LANDLOCK_ACCESS_FS_TRUNCATE, 0);
    assert_eq!(
        fs_access_for_abi(3) & LANDLOCK_ACCESS_FS_TRUNCATE,
        LANDLOCK_ACCESS_FS_TRUNCATE
    );
    assert_eq!(fs_access_for_abi(4) & (1 << 15), 0);
    assert_eq!(fs_access_for_abi(5) & (1 << 15), 1 << 15);

    let err = build_landlock_ruleset(&p, 3).unwrap_err();
    assert!(matches!(err, SandboxError::SandboxUnavailable(_)), "{err}");
    assert!(err.to_string().contains("ABI v4"), "{err}");
    let err = build_landlock_ruleset(&p, 0).unwrap_err();
    assert!(matches!(err, SandboxError::SandboxUnavailable(_)), "{err}");
}

#[test]
fn landlock_write_allowlist_and_path_validation() {
    let mut p = policy("/ws");
    p.write_allowlist = Some(vec!["/ws/src".into()]);
    let plan = build_landlock_ruleset(&p, 4).unwrap();
    let ws = plan.rule("/ws").unwrap();
    assert_eq!(ws & LANDLOCK_ACCESS_FS_WRITE_FILE, 0);
    assert_eq!(ws & LANDLOCK_ACCESS_FS_MAKE_REG, 0);
    assert_eq!(
        ws,
        LANDLOCK_ACCESS_FS_EXECUTE | LANDLOCK_ACCESS_FS_READ_FILE | LANDLOCK_ACCESS_FS_READ_DIR
    );
    assert_eq!(plan.rule("/ws/src"), Some(plan.handled_access_fs));
    p.write_allowlist = Some(vec!["/etc".into()]);
    assert!(matches!(
        build_landlock_ruleset(&p, 4).unwrap_err(),
        SandboxError::PathEscape(_)
    ));

    let mut p = policy("/ws");
    p.deny_read_paths = vec!["relative/secret".into()];
    assert!(matches!(
        build_landlock_ruleset(&p, 4).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    p.deny_read_paths = vec!["/".into()];
    assert!(matches!(
        build_landlock_ruleset(&p, 4).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    p.deny_read_paths = vec!["/ws/secret/".into(), "/ws/secret".into()];
    let plan = build_landlock_ruleset(&p, 4).unwrap();
    assert_eq!(plan.deny_read_paths, vec!["/ws/secret".to_string()]);
}

#[test]
fn landlock_prepare_expands_denied_children_without_following_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let allowed = dir.path().join("allowed.txt");
    let secret = dir.path().join("secret.txt");
    let sub = dir.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(&allowed, "OK").unwrap();
    std::fs::write(&secret, "SECRET").unwrap();
    std::fs::write(sub.join("child.txt"), "CHILD").unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), dir.path().join("escape")).unwrap();

    let mut p = SandboxPolicy::new(&ws, &ws);
    p.system_paths.clear();
    p.tmpfs_paths.clear();
    p.deny_read_paths = vec![secret.to_string_lossy().to_string()];
    let plan = build_landlock_ruleset(&p, 4).unwrap();
    // Pure builder keeps the logical workspace rule and normalized deny list.
    assert!(plan.rule(&ws).is_some());
    let launch = SandboxLaunch::from_landlock_plan(&plan).unwrap();
    let landlock = launch.landlock.unwrap();
    let paths: Vec<String> = landlock
        .rules
        .iter()
        .map(|rule| rule.path.to_string_lossy().to_string())
        .collect();
    assert!(!paths.contains(&secret.to_string_lossy().to_string()));
    assert!(!paths.contains(&outside.path().to_string_lossy().to_string()));
    let allowed_rule = landlock
        .rules
        .iter()
        .find(|rule| rule.path.to_string_lossy() == allowed.to_string_lossy())
        .expect("allowed sibling rule");
    assert_eq!(
        allowed_rule.access & LANDLOCK_ACCESS_FS_READ_FILE,
        LANDLOCK_ACCESS_FS_READ_FILE
    );
    assert_eq!(
        allowed_rule.access & LANDLOCK_ACCESS_FS_READ_DIR,
        0,
        "file rules must not include directory-only rights"
    );
    let sub_rule = landlock
        .rules
        .iter()
        .find(|rule| rule.path.to_string_lossy() == sub.to_string_lossy())
        .expect("allowed subdir rule");
    assert_eq!(
        sub_rule.access & LANDLOCK_ACCESS_FS_READ_FILE,
        LANDLOCK_ACCESS_FS_READ_FILE
    );
    let ws_rule = landlock
        .rules
        .iter()
        .find(|rule| rule.path.to_string_lossy() == ws)
        .expect("workspace parent rule");
    assert_eq!(ws_rule.access & LANDLOCK_ACCESS_FS_READ_FILE, 0);
    assert_eq!(
        ws_rule.access & LANDLOCK_ACCESS_FS_MAKE_REG,
        LANDLOCK_ACCESS_FS_MAKE_REG
    );
    // Symlink escape is never granted as a child rule.
    assert!(!paths.iter().any(|path| path.ends_with("escape")));
}

#[test]
fn seccomp_filter_builder_blocks_dangerous_syscalls() {
    let x86 = build_seccomp_filter(SeccompArch::X86_64);
    assert_eq!(x86[0].code, 0x20);
    assert_eq!(x86[0].k, 4, "load seccomp_data.arch");
    assert_eq!(x86[1].k, AUDIT_ARCH_X86_64);
    assert_eq!(x86[2].k, SECCOMP_RET_ERRNO_EPERM);
    assert_eq!(x86[3].k, 0, "load seccomp_data.nr");
    assert_eq!(x86.last().unwrap().k, SECCOMP_RET_ALLOW);
    let denies = SeccompArch::X86_64.denied_syscalls();
    // 5 prologue insns + x32 JSET/EPERM pair + 2 per denied syscall + ALLOW.
    assert_eq!(x86.len(), 7 + 2 * denies.len());
    assert_eq!(x86[4].code, 0x45, "x32 ABI rejection test");
    assert_eq!(x86[4].k, 0x4000_0000);
    assert_eq!(x86[5].k, SECCOMP_RET_ERRNO_EPERM);
    for nr in [101u32, 165, 321, 323] {
        assert!(denies.contains(&nr));
        assert!(PreparedSeccomp::new(SeccompArch::X86_64).denies(nr));
    }
    assert!(!PreparedSeccomp::new(SeccompArch::X86_64).denies(1));
    for pair in x86[6..x86.len() - 1].chunks(2) {
        assert_eq!(pair[0].code, 0x15);
        assert_eq!(pair[0].jf, 1);
        assert_eq!(pair[1].k, SECCOMP_RET_ERRNO_EPERM);
    }
    assert_eq!(SECCOMP_RET_ERRNO_EPERM & 0xffff, libc::EPERM as u32);

    let arm = build_seccomp_filter(SeccompArch::Aarch64);
    assert_eq!(arm[1].k, AUDIT_ARCH_AARCH64);
    assert!(SeccompArch::Aarch64.denied_syscalls().contains(&117)); // ptrace
    assert!(SeccompArch::Aarch64.denied_syscalls().contains(&40)); // mount
    assert_eq!(
        arm.len(),
        5 + 2 * SeccompArch::Aarch64.denied_syscalls().len()
    );
}
