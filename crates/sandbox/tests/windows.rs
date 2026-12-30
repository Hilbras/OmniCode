//! Windows AppContainer + Job Object builder/probe tests (spec 0031b).
//! Pure builders run on every host; Windows runtime availability is cfg-gated.

use omnicode_sandbox::{
    APP_CONTAINER_NAME, CgroupLimits, INTERNET_CLIENT_CAPABILITY, SandboxError, SandboxPolicy,
    WindowsJobLimits, appcontainer_api_available, build_appcontainer_plan,
    build_appcontainer_sandbox_plan, build_job_limits, ensure_appcontainer_supported,
    probe_appcontainer,
};

fn policy(ws: &str) -> SandboxPolicy {
    let mut p = SandboxPolicy::new(ws, ws);
    p.system_paths = vec!["/usr".into(), "/etc".into(), "/usr".into()];
    p.tmpfs_paths = vec!["/tmp".into()];
    p
}

#[test]
fn appcontainer_plan_defaults_and_capabilities() {
    let mut p = policy("/ws");
    p.cwd = "/ws/sub".into();
    let plan = build_appcontainer_plan("echo hi", "/bin/bash", &p).unwrap();
    assert_eq!(plan.container_name, APP_CONTAINER_NAME);
    assert_eq!(plan.command, "/bin/bash");
    assert_eq!(plan.args, vec!["-c", "echo hi"]);
    assert_eq!(plan.cwd, std::path::PathBuf::from("/ws/sub"));
    assert_eq!(plan.workspace, std::path::PathBuf::from("/ws"));
    assert!(plan.workspace_writable);
    assert!(plan.write_allowlist.is_empty());
    assert_eq!(
        plan.system_paths,
        vec!["/usr".to_string(), "/etc".to_string()]
    );
    assert_eq!(plan.tmpfs_paths, vec!["/tmp".to_string()]);
    assert!(plan.capabilities.is_empty());
    assert!(!plan.share_network);
    assert_eq!(plan.job, WindowsJobLimits::default());

    p.share_network = true;
    let plan = build_appcontainer_plan("echo hi", "/bin/bash", &p).unwrap();
    assert!(plan.share_network);
    assert_eq!(
        plan.capabilities,
        vec![INTERNET_CLIENT_CAPABILITY.to_string()]
    );

    let sp = build_appcontainer_sandbox_plan("echo hi", "/bin/bash", &p).unwrap();
    assert_eq!(sp.backend, "appcontainer");
    assert_eq!(sp.command, "/bin/bash");
    assert_eq!(sp.args, vec!["-c", "echo hi"]);
    assert!(sp.linux.is_none());
    let windows = sp.windows.expect("windows plan");
    assert_eq!(windows.container_name, APP_CONTAINER_NAME);
}

#[test]
fn appcontainer_write_allowlist_and_job_limits() {
    let mut p = policy("/ws");
    p.write_allowlist = Some(vec!["/ws/src".into(), "/ws/src".into()]);
    p.cgroup_limits = CgroupLimits {
        memory_bytes: Some(64 * 1024 * 1024),
        pids_max: Some(16),
    };
    let plan = build_appcontainer_plan("true", "/bin/bash", &p).unwrap();
    assert!(!plan.workspace_writable);
    assert_eq!(plan.write_allowlist, vec!["/ws/src".to_string()]);
    assert_eq!(plan.job.memory_bytes, Some(64 * 1024 * 1024));
    assert_eq!(plan.job.active_processes, Some(16));
    assert_eq!(build_job_limits(&p), plan.job);

    p.write_allowlist = Some(vec!["/etc".into()]);
    assert!(matches!(
        build_appcontainer_plan("true", "/bin/bash", &p).unwrap_err(),
        SandboxError::PathEscape(_)
    ));

    let saturation = WindowsJobLimits::from_limits(&CgroupLimits {
        memory_bytes: None,
        pids_max: Some(u64::MAX),
    });
    assert_eq!(saturation.active_processes, Some(u32::MAX));
}

#[test]
fn appcontainer_deny_read_and_validation() {
    let mut p = policy("/ws");
    p.deny_read_paths = vec!["/ws/secret/".into(), "/ws/.env".into(), "/ws/secret".into()];
    let plan = build_appcontainer_plan("true", "/bin/bash", &p).unwrap();
    assert_eq!(plan.deny_read_paths, vec!["/ws/.env", "/ws/secret"]);

    p.deny_read_paths = vec!["relative".into()];
    assert!(matches!(
        build_appcontainer_plan("true", "/bin/bash", &p).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    p.deny_read_paths = vec!["/".into()];
    assert!(matches!(
        build_appcontainer_plan("true", "/bin/bash", &p).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    let mut empty = policy("/ws");
    assert!(matches!(
        build_appcontainer_plan("", "/bin/bash", &empty).unwrap_err(),
        SandboxError::EmptyCommand
    ));
    assert!(matches!(
        build_appcontainer_plan("echo hi", "bash", &empty).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    empty.cwd = "/etc".into();
    assert!(matches!(
        build_appcontainer_plan("echo hi", "/bin/bash", &empty).unwrap_err(),
        SandboxError::PathEscape(_)
    ));
}

#[test]
fn appcontainer_windows_paths_validate_and_contain() {
    let mut p = SandboxPolicy::new("C:\\Work\\Proj", "C:\\Work\\Proj\\sub");
    p.system_paths = vec!["C:\\Windows".into()];
    p.tmpfs_paths = vec!["C:\\Temp".into()];
    p.write_allowlist = Some(vec!["c:\\work\\proj\\src".into()]);
    p.deny_read_paths = vec!["C:\\Work\\Proj\\secret.txt".into()];
    let plan = build_appcontainer_plan("true", "C:\\Windows\\System32\\cmd.exe", &p).unwrap();
    assert_eq!(plan.workspace, std::path::PathBuf::from("C:\\Work\\Proj"));
    assert_eq!(plan.cwd, std::path::PathBuf::from("C:\\Work\\Proj\\sub"));
    assert_eq!(plan.system_paths, vec!["C:\\Windows".to_string()]);
    assert_eq!(plan.tmpfs_paths, vec!["C:\\Temp".to_string()]);
    assert_eq!(
        plan.write_allowlist,
        vec!["c:\\work\\proj\\src".to_string()]
    );
    assert_eq!(
        plan.deny_read_paths,
        vec!["C:\\Work\\Proj\\secret.txt".to_string()]
    );

    // Relative cwd resolves against the Windows workspace.
    p.cwd = "nested\\dir".into();
    let plan = build_appcontainer_plan("true", "C:\\Windows\\System32\\cmd.exe", &p).unwrap();
    assert_eq!(
        plan.cwd,
        std::path::PathBuf::from("C:\\Work\\Proj\\nested\\dir")
    );

    p.write_allowlist = Some(vec!["C:\\Other".into()]);
    assert!(matches!(
        build_appcontainer_plan("true", "C:\\Windows\\System32\\cmd.exe", &p).unwrap_err(),
        SandboxError::PathEscape(_)
    ));
    p.write_allowlist = None;
    p.cwd = "..\\..\\escape".into();
    assert!(matches!(
        build_appcontainer_plan("true", "C:\\Windows\\System32\\cmd.exe", &p).unwrap_err(),
        SandboxError::PathEscape(_)
    ));
    p.cwd = "C:\\Work\\Proj".into();
    p.workspace = "C:\\".into();
    assert!(matches!(
        build_appcontainer_plan("true", "C:\\Windows\\System32\\cmd.exe", &p).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    p.workspace = "\\\\server\\share\\dir".into();
    p.cwd = "\\\\server\\share\\dir".into();
    let plan = build_appcontainer_plan("true", "cmd.exe", &p).unwrap_err();
    assert!(matches!(plan, SandboxError::InvalidRequest(_)));
}

#[cfg(not(target_os = "windows"))]
#[test]
fn appcontainer_is_typed_unsupported_off_windows() {
    let err = ensure_appcontainer_supported().unwrap_err();
    assert!(
        matches!(err, SandboxError::UnsupportedOperation(_)),
        "{err}"
    );
    assert!(err.to_string().contains("Windows"), "{err}");
    assert!(!appcontainer_api_available());
    let availability = probe_appcontainer();
    assert_eq!(availability.backend, "appcontainer");
    assert!(!availability.available);
    assert!(availability.reason.unwrap().contains("Windows"));
    assert!(matches!(
        build_appcontainer_plan("true", "cmd", &policy("/ws")).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
}

#[cfg(target_os = "windows")]
#[test]
fn appcontainer_probe_on_windows() {
    let availability = probe_appcontainer();
    assert_eq!(availability.backend, "appcontainer");
    if appcontainer_api_available() {
        assert!(availability.available);
        ensure_appcontainer_supported().unwrap();
    } else {
        assert!(!availability.available);
    }
}
