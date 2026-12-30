//! Sandbox argv/paths/selection cases (old `Kaos/src/sandbox` tests).

use omnicode_sandbox::{
    DEFAULT_SYSTEM_PATHS, PrepareRequest, SandboxAvailability, SandboxError, SandboxMode,
    SandboxPolicy, build_bwrap_args, build_bwrap_plan, host_restriction_denial_message,
    is_contained, normalize_sandbox_root, prepare, probe_bwrap, resolve_plan_paths,
    resolve_sandbox_path, sandbox_required_denial_message, select_backend,
};

fn ws_policy() -> SandboxPolicy {
    SandboxPolicy::new("/ws", "/ws")
}

#[test]
fn bwrap_args_bind_workspace_and_hide_home() {
    let policy = SandboxPolicy::new("/ws", "/ws");
    let args = build_bwrap_args(
        &["/bin/bash".into(), "-c".into(), "echo hi".into()],
        &policy,
    )
    .unwrap();
    assert!(args.contains(&"--die-with-parent".to_string()));
    assert!(args.contains(&"--new-session".to_string()));
    assert!(args.contains(&"--unshare-net".to_string()));
    assert!(args.contains(&"--unshare-pid".to_string()));
    assert!(args.contains(&"--unshare-ipc".to_string()));
    // workspace rw bind
    let bind_at = args
        .iter()
        .position(|a| a == "--bind")
        .expect("workspace bind");
    assert_eq!(args[bind_at + 1], "/ws");
    assert_eq!(args[bind_at + 2], "/ws");
    // tmpfs before the workspace bind (workspace under /tmp must stay visible)
    let tmpfs_at = args.iter().position(|a| a == "--tmpfs").expect("tmpfs");
    assert!(tmpfs_at < bind_at, "tmpfs must precede workspace bind");
    // system paths read-only, never the root
    assert!(args.contains(&"--ro-bind-try".to_string()));
    assert!(
        !args.contains(&"/".to_string())
            || args
                .windows(3)
                .all(|w| w[0] != "--ro-bind-try" || w[1] != "/")
    );
    assert_eq!(args[args.len() - 6], "--chdir");
    assert_eq!(args[args.len() - 5], "/ws");
    assert_eq!(args[args.len() - 4], "--");
    assert_eq!(args[args.len() - 3], "/bin/bash");
    assert_eq!(args[args.len() - 2], "-c");
    assert_eq!(args[args.len() - 1], "echo hi");
}

#[test]
fn network_is_shared_only_when_requested() {
    let mut policy = ws_policy();
    policy.share_network = true;
    let args = build_bwrap_args(&["/bin/true".into()], &policy).unwrap();
    assert!(!args.contains(&"--unshare-net".to_string()));
}

#[test]
fn write_allowlist_makes_workspace_read_only() {
    let mut policy = ws_policy();
    policy.write_allowlist = Some(vec!["/ws/src".into(), "/ws/src".into()]);
    let args = build_bwrap_args(&["/bin/true".into()], &policy).unwrap();
    let ro = args
        .iter()
        .position(|a| a == "--ro-bind")
        .expect("ro workspace");
    assert_eq!(args[ro + 1], "/ws");
    let bind = args
        .iter()
        .position(|a| a == "--bind-try")
        .expect("write root");
    assert_eq!(args[bind + 1], "/ws/src");
    // duplicate allowlist entry appears once
    assert_eq!(args.iter().filter(|a| *a == "--bind-try").count(), 1);
}

#[test]
fn write_allowlist_escape_is_rejected() {
    let mut policy = ws_policy();
    policy.write_allowlist = Some(vec!["/etc".into()]);
    let err = build_bwrap_args(&["/bin/true".into()], &policy).unwrap_err();
    assert!(matches!(err, SandboxError::PathEscape(_)), "{err}");
}

#[test]
fn rejects_unsafe_arguments_and_roots() {
    assert!(matches!(
        build_bwrap_args(&[], &ws_policy()),
        Err(SandboxError::EmptyCommand)
    ));
    assert!(
        build_bwrap_args(
            &["/bin/bash".into(), "-c".into(), "a\0b".into()],
            &ws_policy()
        )
        .is_err()
    );
    assert!(normalize_sandbox_root("/").is_err());
    assert!(normalize_sandbox_root("relative").is_err());
    assert!(normalize_sandbox_root("/ws\n").is_err());
    assert_eq!(normalize_sandbox_root("/ws/").unwrap(), "/ws");
}

#[test]
fn cwd_must_stay_inside_workspace() {
    let policy = SandboxPolicy::new("/ws", "/ws/sub");
    let (_, cwd) = resolve_plan_paths(&policy).unwrap();
    assert_eq!(cwd, "/ws/sub");
    let escaped = SandboxPolicy::new("/ws", "/etc");
    let err = resolve_plan_paths(&escaped).unwrap_err();
    assert!(matches!(err, SandboxError::PathEscape(_)), "{err}");
    assert!(resolve_sandbox_path("/ws", "../etc").is_err());
    assert!(is_contained("/ws", "/wsx").eq(&false));
    assert!(is_contained("/ws", "/ws/a"));
}

#[test]
fn plan_wraps_bash_c() {
    let plan = build_bwrap_plan("echo hi", "/bin/bash", &ws_policy()).unwrap();
    assert_eq!(plan.backend, "bwrap");
    assert_eq!(plan.command, "bwrap");
    assert!(
        plan.args
            .windows(3)
            .any(|w| w == ["/bin/bash", "-c", "echo hi"])
    );
}

#[test]
fn selection_prefers_bwrap_and_never_substitutes_a_pin() {
    let available = SandboxAvailability {
        backend: "bwrap",
        available: true,
        version: Some("0.11.1".into()),
        reason: None,
    };
    let sel = select_backend(SandboxMode::Auto, &available, None);
    assert!(sel.enabled);
    assert_eq!(sel.backend, Some("bwrap"));

    let unavailable = SandboxAvailability::unavailable("bwrap missing");
    let sel = select_backend(SandboxMode::Auto, &unavailable, None);
    assert!(!sel.enabled);
    assert_eq!(sel.reason, "sandbox-unavailable");

    // A pinned backend that is unavailable refuses any substitution.
    let sel = select_backend(SandboxMode::Auto, &available, Some("landlock"));
    assert!(!sel.enabled);
    assert_eq!(sel.reason, "preferred-backend-unavailable");
    assert!(sel.message.contains("refuses to substitute"));
}

#[test]
fn prepare_returns_sandbox_direct_or_denied() {
    let available = SandboxAvailability {
        backend: "bwrap",
        available: true,
        version: None,
        reason: None,
    };
    let unavailable = SandboxAvailability::unavailable("no bwrap");

    // Off → direct, no reason.
    match prepare(PrepareRequest {
        mode: SandboxMode::Off,
        policy: ws_policy(),
        availability: &available,
        preferred_backend: None,
        network_shared: false,
        write_roots: None,
        command_line: "echo hi",
        shell_path: "/bin/bash",
        allowed_hosts: None,
        probe: None,
    }) {
        omnicode_sandbox::SandboxPreparation::Direct { reason: None } => {}
        other => panic!("expected direct, got {other:?}"),
    }
    // Auto + available → sandbox.
    match prepare(PrepareRequest {
        mode: SandboxMode::Auto,
        policy: ws_policy(),
        availability: &available,
        preferred_backend: None,
        network_shared: false,
        write_roots: None,
        command_line: "echo hi",
        shell_path: "/bin/bash",
        allowed_hosts: None,
        probe: None,
    }) {
        omnicode_sandbox::SandboxPreparation::Sandbox(plan) => {
            assert_eq!(plan.command, "bwrap");
        }
        other => panic!("expected sandbox, got {other:?}"),
    }
    // Auto + unavailable → direct with reason.
    match prepare(PrepareRequest {
        mode: SandboxMode::Auto,
        policy: ws_policy(),
        availability: &unavailable,
        preferred_backend: None,
        network_shared: false,
        write_roots: None,
        command_line: "echo hi",
        shell_path: "/bin/bash",
        allowed_hosts: None,
        probe: None,
    }) {
        omnicode_sandbox::SandboxPreparation::Direct { reason: Some(_) } => {}
        other => panic!("expected direct with reason, got {other:?}"),
    }
    // Required + unavailable → denied with the old message.
    match prepare(PrepareRequest {
        mode: SandboxMode::Required,
        policy: ws_policy(),
        availability: &unavailable,
        preferred_backend: None,
        network_shared: false,
        write_roots: None,
        command_line: "echo hi",
        shell_path: "/bin/bash",
        allowed_hosts: None,
        probe: None,
    }) {
        omnicode_sandbox::SandboxPreparation::Denied { message } => {
            assert!(
                message.contains("OMNICODE_SANDBOX_MODE=required"),
                "{message}"
            );
            assert!(
                message.contains("no OS sandbox backend is available"),
                "{message}"
            );
            assert_eq!(
                message,
                sandbox_required_denial_message(
                    "no OS sandbox backend is available; required mode refuses to run commands"
                )
            );
        }
        other => panic!("expected denied, got {other:?}"),
    }
    // hosts amendment → always denied.
    let hosts = vec!["api.example.com".to_string()];
    match prepare(PrepareRequest {
        mode: SandboxMode::Off,
        policy: ws_policy(),
        availability: &available,
        preferred_backend: None,
        network_shared: false,
        write_roots: None,
        command_line: "curl x",
        shell_path: "/bin/bash",
        allowed_hosts: Some(&hosts),
        probe: None,
    }) {
        omnicode_sandbox::SandboxPreparation::Denied { message } => {
            assert_eq!(message, host_restriction_denial_message(&hosts));
            assert!(message.contains("api.example.com"), "{message}");
        }
        other => panic!("expected denied, got {other:?}"),
    }
}

#[test]
fn probe_bwrap_reports_host_availability() {
    let availability = probe_bwrap(5_000);
    assert_eq!(availability.backend, "bwrap");
    // On a Linux host with bwrap installed the probe succeeds and reports a version.
    if availability.available {
        assert!(availability.version.is_some(), "version should be reported");
    }
}

#[test]
fn default_system_paths_never_include_root() {
    assert!(!DEFAULT_SYSTEM_PATHS.contains(&"/"));
    assert!(DEFAULT_SYSTEM_PATHS.contains(&"/usr"));
}
