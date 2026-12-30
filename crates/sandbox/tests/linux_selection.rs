//! Probe matrix, selection and prepare dispatch for Linux backends (spec 0031a).

use omnicode_sandbox::linux::cgroup::CgroupAvailability;
use omnicode_sandbox::{
    PrepareRequest, SandboxAvailability, SandboxMode, SandboxPolicy, SandboxPreparation,
    SandboxProbe, build_bwrap_landlock_plan, build_landlock_plan, build_seccomp_plan, prepare,
    select_backend_from_probe, select_backend_from_probe_with,
};

fn policy(workspace: &str) -> SandboxPolicy {
    SandboxPolicy::new(workspace, workspace)
}

fn probe(bwrap: bool, landlock: bool, seccomp: bool) -> SandboxProbe {
    let cgroup = CgroupAvailability {
        root: "/sys/fs/cgroup".into(),
        memory: true,
        pids: true,
        writable: false,
        reason: Some("not writable".into()),
    };
    SandboxProbe {
        bwrap: SandboxAvailability::new(
            "bwrap",
            bwrap,
            bwrap.then(|| "0.11.1".into()),
            (!bwrap).then(|| "bwrap missing".into()),
        ),
        landlock: SandboxAvailability::new(
            "landlock",
            landlock,
            landlock.then(|| "abi 4".into()),
            (!landlock).then(|| "landlock missing".into()),
        ),
        landlock_abi: landlock.then_some(4),
        seccomp: SandboxAvailability::new(
            "seccomp",
            seccomp,
            None,
            (!seccomp).then(|| "seccomp missing".into()),
        ),
        cgroup,
        helper: Some("/usr/bin/omnicode-sandbox-exec".into()),
        seatbelt: SandboxAvailability::new(
            "seatbelt",
            false,
            None,
            Some("seatbelt requires macOS (host platform: linux)".into()),
        ),
        appcontainer: SandboxAvailability::new(
            "appcontainer",
            false,
            None,
            Some("Windows AppContainer requires Windows (host platform: linux)".into()),
        ),
    }
}

#[test]
fn probe_selection_matrix_and_pinned_refusal() {
    let all = probe(true, true, true);
    assert_eq!(
        select_backend_from_probe(SandboxMode::Auto, &all, None).backend,
        Some("bwrap")
    );
    assert_eq!(
        select_backend_from_probe_with(SandboxMode::Auto, &all, None, true).backend,
        Some("bwrap+landlock")
    );
    let no_bwrap = probe(false, true, true);
    let sel = select_backend_from_probe(SandboxMode::Auto, &no_bwrap, None);
    assert_eq!(sel.backend, Some("landlock"));
    let only_seccomp = probe(false, false, true);
    assert_eq!(
        select_backend_from_probe(SandboxMode::Auto, &only_seccomp, None).backend,
        Some("seccomp")
    );
    let sel = select_backend_from_probe_with(SandboxMode::Auto, &only_seccomp, None, true);
    assert!(!sel.enabled);
    assert_eq!(sel.reason, "sandbox-unavailable");

    let sel = select_backend_from_probe(SandboxMode::Auto, &all, Some("landlock"));
    assert_eq!(sel.backend, Some("landlock"));
    assert_eq!(
        select_backend_from_probe(SandboxMode::Auto, &all, Some("bwrap+landlock")).backend,
        Some("bwrap+landlock")
    );
    let missing = select_backend_from_probe(SandboxMode::Auto, &all, Some("seatbelt"));
    assert!(!missing.enabled);
    assert_eq!(missing.reason, "preferred-backend-unavailable");
    assert!(missing.message.contains("refuses to substitute"));
    let unavailable = select_backend_from_probe(SandboxMode::Required, &no_bwrap, Some("bwrap"));
    assert!(!unavailable.enabled);
    assert!(unavailable.message.contains("bwrap missing"));
    assert!(
        all.composed_availability("bwrap+landlock")
            .unwrap()
            .available
    );
    assert!(
        !no_bwrap
            .composed_availability("bwrap+landlock")
            .unwrap()
            .available
    );

    // Platform backends join selection when their probe reports available.
    let mut mac = probe(false, false, false);
    mac.seatbelt = SandboxAvailability::new("seatbelt", true, None, None);
    assert_eq!(
        select_backend_from_probe(SandboxMode::Auto, &mac, None).backend,
        Some("seatbelt")
    );
    assert_eq!(
        select_backend_from_probe_with(SandboxMode::Auto, &mac, None, true).backend,
        Some("seatbelt")
    );
    let mut win = probe(false, false, false);
    win.appcontainer = SandboxAvailability::new("appcontainer", true, None, None);
    assert_eq!(
        select_backend_from_probe(SandboxMode::Auto, &win, None).backend,
        Some("appcontainer")
    );
    assert_eq!(
        select_backend_from_probe_with(SandboxMode::Auto, &win, None, true).backend,
        Some("appcontainer")
    );
}

fn req<'a>(
    mode: SandboxMode,
    policy: SandboxPolicy,
    probe: &'a SandboxProbe,
    preferred: Option<&'a str>,
) -> PrepareRequest<'a> {
    PrepareRequest {
        mode,
        policy,
        availability: &probe.bwrap,
        preferred_backend: preferred,
        network_shared: false,
        write_roots: None,
        command_line: "echo hi",
        shell_path: "/bin/bash",
        allowed_hosts: None,
        probe: Some(probe),
    }
}

#[test]
fn prepare_with_probe_builds_each_backend() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let mut p = policy(&ws);
    p.system_paths.clear();
    p.tmpfs_paths.clear();
    let probe = probe(true, true, true);

    match prepare(req(
        SandboxMode::Required,
        p.clone(),
        &probe,
        Some("landlock"),
    )) {
        SandboxPreparation::Sandbox(plan) => {
            assert_eq!(plan.backend, "landlock");
            assert_eq!(plan.command, "/bin/bash");
            assert_eq!(plan.args, vec!["-c", "echo hi"]);
            let launch = plan.linux.expect("linux launch");
            assert!(launch.landlock.is_some());
            assert!(launch.seccomp.is_none());
        }
        other => panic!("expected landlock plan, got {other:?}"),
    }
    match prepare(req(
        SandboxMode::Required,
        p.clone(),
        &probe,
        Some("seccomp"),
    )) {
        SandboxPreparation::Sandbox(plan) => {
            assert_eq!(plan.backend, "seccomp");
            let launch = plan.linux.expect("linux launch");
            assert!(launch.seccomp.as_ref().unwrap().denies(101));
            assert!(launch.landlock.is_none());
        }
        other => panic!("expected seccomp plan, got {other:?}"),
    }
    match prepare(req(
        SandboxMode::Required,
        p.clone(),
        &probe,
        Some("bwrap+landlock"),
    )) {
        SandboxPreparation::Sandbox(plan) => {
            assert_eq!(plan.backend, "bwrap+landlock");
            assert_eq!(plan.command, "bwrap");
            assert!(plan.args.contains(&"--unshare-net".to_string()));
            assert!(
                plan.args.iter().any(|arg| arg == "/omnicode-sandbox-exec"),
                "helper must be bound and invoked: {:?}",
                plan.args
            );
            assert!(plan.args.contains(&"--spec".to_string()));
        }
        other => panic!("expected composed plan, got {other:?}"),
    }
    match prepare(req(SandboxMode::Required, p.clone(), &probe, Some("bwrap"))) {
        SandboxPreparation::Sandbox(plan) => {
            assert_eq!(plan.backend, "bwrap");
            assert!(plan.linux.is_none());
        }
        other => panic!("expected bwrap plan, got {other:?}"),
    }

    // deny_read_paths excludes plain bwrap/seccomp in auto selection and makes
    // bwrap refuse when pinned.
    let mut denied = p.clone();
    denied.deny_read_paths = vec![format!("{ws}/secret")];
    match prepare(req(SandboxMode::Auto, denied.clone(), &probe, None)) {
        SandboxPreparation::Sandbox(plan) => assert_eq!(plan.backend, "bwrap+landlock"),
        other => panic!("expected bwrap+landlock, got {other:?}"),
    }
    match prepare(req(
        SandboxMode::Required,
        denied.clone(),
        &probe,
        Some("bwrap"),
    )) {
        SandboxPreparation::Denied { message } => {
            assert!(message.contains("deny_read_paths"), "{message}");
            assert!(message.contains("landlock"), "{message}");
        }
        other => panic!("expected denial, got {other:?}"),
    }
    match prepare(req(
        SandboxMode::Required,
        denied.clone(),
        &probe,
        Some("seccomp"),
    )) {
        SandboxPreparation::Denied { message } => {
            assert!(message.contains("deny_read_paths"), "{message}");
        }
        other => panic!("expected denial, got {other:?}"),
    }
    assert!(matches!(
        prepare(req(SandboxMode::Auto, denied, &probe, Some("bwrap"))),
        SandboxPreparation::Direct { reason: Some(reason) } if reason.contains("deny_read_paths")
    ));

    // Public builder entry points are callable directly.
    let no_deny = policy(&ws);
    let landlock = build_landlock_plan("true", "/bin/bash", &no_deny, 4, None).unwrap();
    assert_eq!(landlock.backend, "landlock");
    let seccomp = build_seccomp_plan("true", "/bin/bash", &no_deny, None).unwrap();
    assert_eq!(seccomp.backend, "seccomp");
    let composed = build_bwrap_landlock_plan("true", "/bin/bash", &no_deny, 4, None).unwrap();
    assert_eq!(composed.backend, "bwrap+landlock");
}
