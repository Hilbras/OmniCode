//! macOS Seatbelt profile/plan builder tests (spec 0031b); pure builders run
//! on every host, host gating is tested on non-macOS / macOS via cfg.

use omnicode_sandbox::{
    SandboxError, SandboxPolicy, build_seatbelt_plan, build_seatbelt_profile,
    ensure_seatbelt_supported, probe_sandbox_exec, probe_seatbelt,
};

fn policy(ws: &str) -> SandboxPolicy {
    let mut p = SandboxPolicy::new(ws, ws);
    p.system_paths = vec!["/usr".into(), "/etc".into()];
    p.tmpfs_paths = vec!["/tmp".into()];
    p
}

#[test]
fn seatbelt_profile_default_denies_network_and_allows_workspace_and_tmp() {
    let p = policy("/ws");
    let profile = build_seatbelt_profile(&p).unwrap();
    assert!(
        profile.starts_with("(version 1)\n(deny default)\n"),
        "{profile}"
    );
    assert!(profile.contains("(allow process*)"));
    assert!(
        profile.contains("(allow file-read*\n    (subpath \"/usr\")\n    (subpath \"/etc\")"),
        "{profile}"
    );
    // macOS base read paths are added.
    for base in [
        "/System",
        "/Library",
        "/private/etc",
        "/private/var/db",
        "/dev",
    ] {
        assert!(
            profile.contains(&format!("(subpath \"{base}\")")),
            "{base}: {profile}"
        );
    }
    // tmpfs /tmp and its macOS alias are writable.
    assert!(profile.contains("(allow file-read* file-write*\n    (subpath \"/tmp\")\n    (subpath \"/private/tmp\")\n)"), "{profile}");
    // workspace read/write.
    assert!(
        profile.contains("(allow file-read* file-write*\n    (subpath \"/ws\")\n)"),
        "{profile}"
    );
    assert!(profile.contains("(deny network*)"), "{profile}");
    assert!(!profile.contains("(allow network*)"), "{profile}");
}

#[test]
fn seatbelt_profile_shared_network_and_write_allowlist() {
    let mut p = policy("/ws");
    p.share_network = true;
    p.write_allowlist = Some(vec!["/ws/src".into(), "/ws/src".into()]);
    let profile = build_seatbelt_profile(&p).unwrap();
    assert!(profile.contains("(allow network*)"), "{profile}");
    assert!(!profile.contains("(deny network*)"), "{profile}");
    assert!(
        profile.contains("(allow file-read*\n    (subpath \"/ws\")\n)"),
        "{profile}"
    );
    assert!(
        profile.contains("(allow file-read* file-write*\n    (subpath \"/ws/src\")\n)"),
        "{profile}"
    );
    // Duplicate allowlist entry appears once.
    assert_eq!(
        profile.matches("(subpath \"/ws/src\")").count(),
        1,
        "{profile}"
    );

    p.write_allowlist = Some(vec!["/etc".into()]);
    let err = build_seatbelt_profile(&p).unwrap_err();
    assert!(matches!(err, SandboxError::PathEscape(_)), "{err}");
}

#[test]
fn seatbelt_profile_deny_read_appears_after_workspace_allow() {
    let mut p = policy("/ws");
    p.deny_read_paths = vec!["/ws/secret/".into(), "/ws/secret".into(), "/ws/.env".into()];
    let profile = build_seatbelt_profile(&p).unwrap();
    let workspace_allow = profile.find("(subpath \"/ws\")").unwrap();
    let deny_pos = profile.find("(deny file-read*").expect("deny read rule");
    assert!(deny_pos > workspace_allow, "{profile}");
    assert!(
        profile.contains(
            "(deny file-read*\n    (subpath \"/ws/.env\")\n    (subpath \"/ws/secret\")\n)"
        ),
        "{profile}"
    );
    // Normalized/deduped deny list appears once.
    assert_eq!(
        profile.matches("(subpath \"/ws/secret\")").count(),
        1,
        "{profile}"
    );
}

#[test]
fn seatbelt_profile_rejects_unsafe_paths() {
    let mut p = policy("/ws");
    p.system_paths = vec!["relative".into()];
    assert!(matches!(
        build_seatbelt_profile(&p).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    p = policy("/ws");
    p.tmpfs_paths = vec!["/".into()];
    assert!(matches!(
        build_seatbelt_profile(&p).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    p = policy("/ws");
    p.deny_read_paths = vec!["/ws/\"evil".into()];
    assert!(matches!(
        build_seatbelt_profile(&p).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    p = policy("/ws");
    p.deny_read_paths = vec!["/ws/back\\slash".into()];
    assert!(matches!(
        build_seatbelt_profile(&p).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    p = policy("/ws");
    p.workspace = "/ws\"quote".into();
    p.cwd = "/ws\"quote".into();
    assert!(matches!(
        build_seatbelt_profile(&p).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
}

#[test]
fn seatbelt_plan_wraps_sandbox_exec_p() {
    let mut p = policy("/ws");
    p.cwd = "/ws/sub".into();
    let plan = build_seatbelt_plan("echo hi", "/bin/bash", &p).unwrap();
    assert_eq!(plan.backend, "seatbelt");
    assert_eq!(plan.command, "sandbox-exec");
    assert_eq!(plan.args[0], "-p");
    assert!(plan.args[1].starts_with("(version 1)"));
    assert_eq!(&plan.args[2..], &["/bin/bash", "-c", "echo hi"]);
    assert_eq!(plan.cwd, std::path::PathBuf::from("/ws/sub"));
    assert!(plan.linux.is_none());
    assert!(plan.windows.is_none());

    assert!(matches!(
        build_seatbelt_plan("", "/bin/bash", &p).unwrap_err(),
        SandboxError::EmptyCommand
    ));
    assert!(matches!(
        build_seatbelt_plan("echo hi", "bash", &p).unwrap_err(),
        SandboxError::InvalidRequest(_)
    ));
    let escaped = SandboxPolicy::new("/ws", "/etc");
    assert!(matches!(
        build_seatbelt_plan("echo hi", "/bin/bash", &escaped).unwrap_err(),
        SandboxError::PathEscape(_)
    ));
}

#[cfg(not(target_os = "macos"))]
#[test]
fn seatbelt_is_typed_unsupported_off_macos() {
    let err = ensure_seatbelt_supported().unwrap_err();
    assert!(
        matches!(err, SandboxError::UnsupportedOperation(_)),
        "{err}"
    );
    assert!(err.to_string().contains("macOS"), "{err}");
    for availability in [probe_seatbelt(1_000), probe_sandbox_exec(1_000)] {
        assert_eq!(availability.backend, "seatbelt");
        assert!(!availability.available);
        assert!(availability.reason.unwrap().contains("macOS"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seatbelt_is_supported_on_macos() {
    ensure_seatbelt_supported().unwrap();
    let availability = probe_seatbelt(5_000);
    assert_eq!(availability.backend, "seatbelt");
}

#[cfg(target_os = "macos")]
#[test]
fn seatbelt_enforced_on_macos_when_available() {
    let availability = probe_sandbox_exec(5_000);
    if !availability.available {
        eprintln!("skipping seatbelt enforcement: {:?}", availability.reason);
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let ws = dir.path().to_string_lossy().to_string();
    let sub = dir.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(dir.path().join("allowed.txt"), "ALLOWED").unwrap();
    let secret = dir.path().join("secret.txt");
    std::fs::write(&secret, "SECRET").unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_file = outside.path().join("escaped.txt");

    let mut p = policy(&ws);
    p.tmpfs_paths.clear();
    p.deny_read_paths = vec![secret.to_string_lossy().to_string()];
    let script = format!(
        "cat allowed.txt && echo ALLOWED_OK; \
         cat secret.txt && echo SECRET_READ || echo SECRET_DENIED; \
         echo X > sub/new.txt && echo SUB_OK || echo SUB_FAIL; \
         touch {} && echo OUTSIDE_WRITE || echo OUTSIDE_DENIED",
        outside_file.display()
    );
    let plan = build_seatbelt_plan(&script, "/bin/sh", &p).unwrap();
    let output = std::process::Command::new(&plan.command)
        .args(&plan.args)
        .current_dir(&plan.cwd)
        .output()
        .expect("run sandbox-exec");
    let text = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "seatbelt run failed: stdout={text} stderr={stderr}"
    );
    assert!(text.contains("ALLOWED_OK"), "{text} / {stderr}");
    assert!(text.contains("SECRET_DENIED"), "{text} / {stderr}");
    assert!(!text.contains("SECRET_READ"), "{text}");
    assert!(text.contains("SUB_OK"), "{text} / {stderr}");
    assert!(text.contains("OUTSIDE_DENIED"), "{text} / {stderr}");
    assert!(!outside_file.exists());
    assert!(sub.join("new.txt").exists());
}
