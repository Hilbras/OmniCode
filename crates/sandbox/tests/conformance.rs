//! Cross-backend conformance suite (spec 0031b): the same policy cases run
//! against every pure backend builder; platform enforcement stays probe-gated
//! in the backend-specific tests.

use std::path::PathBuf;

use omnicode_sandbox::linux::cgroup::CgroupAvailability;
use omnicode_sandbox::{
    PrepareRequest, SandboxAvailability, SandboxError, SandboxMode, SandboxPlan, SandboxPolicy,
    SandboxPreparation, SandboxProbe, build_appcontainer_sandbox_plan, build_bwrap_plan,
    build_landlock_plan, build_landlock_ruleset, build_seatbelt_plan, build_seccomp_plan, prepare,
    probe_all, select_backend_from_probe,
};

type Builder = fn(&str, &str, &SandboxPolicy) -> Result<SandboxPlan, SandboxError>;

fn build_bwrap(c: &str, s: &str, p: &SandboxPolicy) -> Result<SandboxPlan, SandboxError> {
    build_bwrap_plan(c, s, p)
}

fn build_landlock(c: &str, s: &str, p: &SandboxPolicy) -> Result<SandboxPlan, SandboxError> {
    build_landlock_plan(c, s, p, 4, None)
}

fn build_seccomp(c: &str, s: &str, p: &SandboxPolicy) -> Result<SandboxPlan, SandboxError> {
    build_seccomp_plan(c, s, p, None)
}

fn build_seatbelt(c: &str, s: &str, p: &SandboxPolicy) -> Result<SandboxPlan, SandboxError> {
    build_seatbelt_plan(c, s, p)
}

fn build_appcontainer(c: &str, s: &str, p: &SandboxPolicy) -> Result<SandboxPlan, SandboxError> {
    build_appcontainer_sandbox_plan(c, s, p)
}

fn backends() -> Vec<(&'static str, Builder)> {
    vec![
        ("bwrap", build_bwrap as Builder),
        ("landlock", build_landlock as Builder),
        ("seccomp", build_seccomp as Builder),
        ("seatbelt", build_seatbelt as Builder),
        ("appcontainer", build_appcontainer as Builder),
    ]
}

fn policy(workspace: &str) -> SandboxPolicy {
    let mut p = SandboxPolicy::new(workspace, workspace);
    p.system_paths.clear();
    p.tmpfs_paths = vec!["/tmp".into()];
    p
}

#[test]
fn all_backends_reject_invalid_common_inputs() {
    let p = policy("/ws");
    for (name, build) in backends() {
        assert!(
            matches!(build("", "/bin/bash", &p), Err(SandboxError::EmptyCommand)),
            "{name}: empty command"
        );
        assert!(
            matches!(
                build("echo hi", "bash", &p),
                Err(SandboxError::InvalidRequest(_))
            ),
            "{name}: relative shell"
        );
        let escaped = SandboxPolicy::new("/ws", "/etc");
        assert!(
            matches!(
                build("echo hi", "/bin/bash", &escaped),
                Err(SandboxError::PathEscape(_))
            ),
            "{name}: cwd escape"
        );
    }
}

#[test]
fn all_backends_wrap_shell_commands_with_cwd() {
    let p = {
        let mut p = policy("/ws");
        p.cwd = "/ws/sub".into();
        p
    };
    for (name, build) in backends() {
        let plan = build("echo hi", "/bin/bash", &p).unwrap();
        assert_eq!(plan.cwd, PathBuf::from("/ws/sub"), "{name}");
        let mut combined = vec![plan.command.clone()];
        combined.extend(plan.args.clone());
        let joined = combined.join(" ");
        assert!(joined.contains("-c"), "{name}: {joined}");
        assert!(joined.contains("echo hi"), "{name}: {joined}");
    }
}

#[test]
fn workspace_tmp_and_network_policy_reflection() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let mut p = policy(&ws);

    // bwrap
    let bwrap = build_bwrap("true", "/bin/bash", &p).unwrap();
    assert!(bwrap.args.windows(3).any(|w| w == ["--bind", &ws, &ws]));
    assert!(bwrap.args.windows(2).any(|w| w == ["--tmpfs", "/tmp"]));
    assert!(bwrap.args.contains(&"--unshare-net".to_string()));

    // landlock (ruleset plan plus prepared launch)
    let ruleset = build_landlock_ruleset(&p, 4).unwrap();
    assert_eq!(ruleset.rule(&ws), Some(ruleset.handled_access_fs));
    assert!(ruleset.rule("/tmp").is_none());
    assert!(ruleset.network_restricted);
    let landlock = build_landlock("true", "/bin/bash", &p).unwrap();
    let launch = *landlock.linux.expect("landlock launch");
    let prepared = launch.landlock.expect("prepared landlock");
    assert!(
        prepared
            .rules
            .iter()
            .any(|r| r.path.to_string_lossy() == ws && r.access & (1 << 2) != 0)
    );
    assert_eq!(prepared.handled_access_net, 3);

    // seatbelt
    let seatbelt = build_seatbelt("true", "/bin/bash", &p).unwrap();
    let profile = &seatbelt.args[1];
    assert!(
        profile.contains(&format!("(subpath \"{ws}\")")),
        "{profile}"
    );
    assert!(profile.contains("(subpath \"/tmp\")"), "{profile}");
    assert!(profile.contains("(deny network*)"), "{profile}");

    // appcontainer
    let appcontainer = build_appcontainer("true", "/bin/bash", &p).unwrap();
    let windows = appcontainer.windows.as_ref().expect("windows plan");
    assert_eq!(windows.workspace, PathBuf::from(&ws));
    assert!(windows.workspace_writable);
    assert!(windows.tmpfs_paths.contains(&"/tmp".to_string()));
    assert!(windows.capabilities.is_empty());

    // network shared toggles backend-specific network rules
    p.share_network = true;
    let bwrap = build_bwrap("true", "/bin/bash", &p).unwrap();
    assert!(!bwrap.args.contains(&"--unshare-net".to_string()));
    let ruleset = build_landlock_ruleset(&p, 4).unwrap();
    assert_eq!(ruleset.handled_access_net, 0);
    assert!(!ruleset.network_restricted);
    let seatbelt = build_seatbelt("true", "/bin/bash", &p).unwrap();
    assert!(seatbelt.args[1].contains("(allow network*)"));
    assert!(!seatbelt.args[1].contains("(deny network*)"));
    let appcontainer = build_appcontainer("true", "/bin/bash", &p).unwrap();
    let windows = appcontainer.windows.as_ref().unwrap();
    assert!(windows.share_network);
    assert!(windows.capabilities.contains(&"internetClient".to_string()));
}

#[test]
fn write_allowlist_conformance_and_escape_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let src = format!("{ws}/src");
    std::fs::create_dir_all(&src).unwrap();
    let mut p = policy(&ws);
    p.write_allowlist = Some(vec![src.clone(), src.clone()]);

    let bwrap = build_bwrap("true", "/bin/bash", &p).unwrap();
    assert!(bwrap.args.windows(3).any(|w| w == ["--ro-bind", &ws, &ws]));
    assert!(
        bwrap
            .args
            .windows(3)
            .any(|w| w == ["--bind-try", &src, &src])
    );
    assert_eq!(bwrap.args.iter().filter(|a| *a == "--bind-try").count(), 1);

    let ruleset = build_landlock_ruleset(&p, 4).unwrap();
    let ws_rule = ruleset.rule(&ws).unwrap();
    assert_eq!(ws_rule & (1 << 1), 0, "workspace write must be read-only");
    assert_eq!(ruleset.rule(&src), Some(ruleset.handled_access_fs));

    let seatbelt = build_seatbelt("true", "/bin/bash", &p).unwrap();
    let profile = &seatbelt.args[1];
    assert!(
        profile.contains(&format!("(allow file-read*\n    (subpath \"{ws}\")\n)")),
        "{profile}"
    );
    assert!(
        profile.contains(&format!("(subpath \"{src}\")")),
        "{profile}"
    );
    assert_eq!(profile.matches(&format!("(subpath \"{src}\")")).count(), 1);

    let appcontainer = build_appcontainer("true", "/bin/bash", &p).unwrap();
    let windows = appcontainer.windows.as_ref().unwrap();
    assert!(!windows.workspace_writable);
    assert_eq!(windows.write_allowlist, vec![src.clone()]);

    // Escape is refused by every filesystem-enforcing backend.
    let mut escaped = policy(&ws);
    escaped.write_allowlist = Some(vec!["/etc".into()]);
    for (name, build) in backends() {
        if name == "seccomp" {
            continue; // syscall-only backend has no filesystem write allowlist
        }
        assert!(
            matches!(
                build("true", "/bin/bash", &escaped),
                Err(SandboxError::PathEscape(_))
            ),
            "{name}: write allowlist escape"
        );
    }
}

#[test]
fn deny_read_conformance_and_refusal_matrix() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let secret = format!("{ws}/secret.txt");
    std::fs::write(&secret, "SECRET").unwrap();
    let canonical_secret = std::fs::canonicalize(&secret)
        .unwrap()
        .to_string_lossy()
        .to_string();
    let mut p = policy(&ws);
    p.deny_read_paths = vec![secret.clone(), format!("{secret}/")];

    for name in ["bwrap", "seccomp"] {
        let build = if name == "bwrap" {
            build_bwrap as Builder
        } else {
            build_seccomp as Builder
        };
        let err = build("true", "/bin/bash", &p).unwrap_err();
        assert!(
            matches!(err, SandboxError::UnsupportedOperation(_)),
            "{name}: {err}"
        );
        assert!(err.to_string().contains("deny_read_paths"), "{name}: {err}");
    }

    let landlock = build_landlock("true", "/bin/bash", &p).unwrap();
    let launch = *landlock.linux.expect("landlock launch");
    let prepared = launch.landlock.expect("prepared landlock");
    assert!(
        prepared
            .rules
            .iter()
            .all(|rule| rule.path.to_string_lossy() != canonical_secret)
    );

    let composed = build_seatbelt("true", "/bin/bash", &p).unwrap();
    let profile = &composed.args[1];
    assert!(
        profile.contains(&format!("(deny file-read*\n    (subpath \"{secret}\")\n)")),
        "{profile}"
    );
    assert_eq!(
        profile.matches(&format!("(subpath \"{secret}\")")).count(),
        1
    );

    let appcontainer = build_appcontainer("true", "/bin/bash", &p).unwrap();
    let windows = appcontainer.windows.as_ref().unwrap();
    assert_eq!(windows.deny_read_paths, vec![secret.clone()]);

    // bwrap+landlock supports read denial when the helper binary exists.
    if omnicode_sandbox::linux::resolve_helper_path().is_some() {
        let plan =
            omnicode_sandbox::build_bwrap_landlock_plan("true", "/bin/bash", &p, 4, None).unwrap();
        let spec_at = plan
            .args
            .iter()
            .position(|arg| arg == "--spec")
            .expect("spec argument")
            + 1;
        let bytes = omnicode_sandbox::linux::decode_hex(&plan.args[spec_at]).unwrap();
        let prepared = omnicode_sandbox::linux::decode_prepared_landlock(&bytes).unwrap();
        assert!(
            prepared
                .rules
                .iter()
                .all(|rule| rule.path.to_string_lossy() != canonical_secret)
        );
    }
}

fn fake_probe() -> SandboxProbe {
    let cgroup = CgroupAvailability {
        root: "/sys/fs/cgroup".into(),
        memory: true,
        pids: true,
        writable: false,
        reason: Some("not writable".into()),
    };
    let unavailable = |backend: &'static str| {
        SandboxAvailability::new(backend, false, None, Some(format!("{backend} missing")))
    };
    SandboxProbe {
        bwrap: unavailable("bwrap"),
        landlock: unavailable("landlock"),
        landlock_abi: None,
        seccomp: unavailable("seccomp"),
        cgroup,
        helper: None,
        seatbelt: unavailable("seatbelt"),
        appcontainer: unavailable("appcontainer"),
    }
}

#[test]
fn platform_plans_are_selected_and_prepared() {
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let mut p = policy(&ws);
    p.system_paths.clear();
    p.tmpfs_paths.clear();

    let mut probe = fake_probe();
    probe.seatbelt = SandboxAvailability::new("seatbelt", true, None, None);
    let req = PrepareRequest {
        mode: SandboxMode::Required,
        policy: p.clone(),
        availability: &probe.seatbelt,
        preferred_backend: None,
        network_shared: false,
        write_roots: None,
        command_line: "echo hi",
        shell_path: "/bin/bash",
        allowed_hosts: None,
        probe: Some(&probe),
    };
    match prepare(req) {
        SandboxPreparation::Sandbox(plan) => {
            assert_eq!(plan.backend, "seatbelt");
            assert_eq!(plan.command, "sandbox-exec");
            assert_eq!(plan.args[0], "-p");
        }
        other => panic!("expected seatbelt plan, got {other:?}"),
    }

    let mut probe = fake_probe();
    probe.appcontainer = SandboxAvailability::new("appcontainer", true, None, None);
    assert_eq!(
        select_backend_from_probe(SandboxMode::Auto, &probe, None).backend,
        Some("appcontainer")
    );
    #[cfg(not(target_os = "windows"))]
    {
        let req = PrepareRequest {
            mode: SandboxMode::Required,
            policy: p.clone(),
            availability: &probe.appcontainer,
            preferred_backend: Some("appcontainer"),
            network_shared: false,
            write_roots: None,
            command_line: "echo hi",
            shell_path: "/bin/bash",
            allowed_hosts: None,
            probe: Some(&probe),
        };
        match prepare(req) {
            SandboxPreparation::Sandbox(plan) => {
                assert_eq!(plan.backend, "appcontainer");
                assert!(plan.windows.is_some());
            }
            other => panic!("expected appcontainer plan, got {other:?}"),
        }
    }

    // Capability/read-denial matrix and host probe shape.
    let probe = probe_all(3_000);
    assert!(!probe.supports_read_denial("bwrap"));
    assert!(!probe.supports_read_denial("seccomp"));
    for backend in ["landlock", "bwrap+landlock", "seatbelt", "appcontainer"] {
        assert!(probe.supports_read_denial(backend), "{backend}");
    }
    assert_eq!(probe.seatbelt.backend, "seatbelt");
    assert_eq!(probe.appcontainer.backend, "appcontainer");
    #[cfg(not(target_os = "macos"))]
    assert!(!probe.seatbelt.available);
    #[cfg(not(target_os = "windows"))]
    assert!(!probe.appcontainer.available);
}
