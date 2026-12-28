//! Shell runtime assembly: config → ShellPolicy (dangerous guard, exec-policy
//! file loading fail-closed, sandbox settings).

use omnicode_config::{Config, parse_toml};
use omnicode_sandbox::SandboxMode;
use omnicode_sdk::shell_runtime::shell_policy_for;

#[test]
fn defaults_give_guard_on_and_sandbox_auto() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::default();
    let policy = shell_policy_for(&config, dir.path()).unwrap();
    assert!(policy.dangerous_guard);
    assert!(policy.exec.is_none());
    let sandbox = policy.sandbox.as_deref().unwrap();
    assert_eq!(sandbox.mode, SandboxMode::Auto);
    assert!(!sandbox.network_shared);
}

#[test]
fn dangerous_guard_can_be_disabled_in_config() {
    let dir = tempfile::tempdir().unwrap();
    let config = parse_toml("[permissions]\ndangerous_command_guard = false\n").unwrap();
    let policy = shell_policy_for(&config, dir.path()).unwrap();
    assert!(!policy.dangerous_guard);
}

#[test]
fn exec_policy_file_loads_relative_to_home() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(
        dir.path().join("policy.json"),
        r#"{"version":1,"rules":[{"decision":"forbidden","prefix":"terraform destroy"}]}"#,
    )
    .unwrap();
    let config = parse_toml("[permissions]\nexec_policy = \"policy.json\"\n").unwrap();
    let policy = shell_policy_for(&config, dir.path()).unwrap();
    let exec = policy.exec.as_ref().expect("exec policy loaded");
    assert_eq!(exec.rules.len(), 1);
    assert_eq!(exec.opaque.as_str(), "forbidden");
}

#[test]
fn broken_exec_policy_file_fails_closed() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("policy.json"), "{not json").unwrap();
    let config = parse_toml("[permissions]\nexec_policy = \"policy.json\"\n").unwrap();
    let err = shell_policy_for(&config, dir.path()).unwrap_err();
    assert!(err.message.contains("exec policy"), "{:?}", err.message);
    assert!(err.message.contains("policy.json"), "{:?}", err.message);
}

#[test]
fn sandbox_mode_from_config_section() {
    let dir = tempfile::tempdir().unwrap();
    let config = parse_toml(
        "[sandbox]\nmode = \"required\"\nbackend = \"bwrap\"\nwrite_roots = [\"/ws/src\"]\n",
    )
    .unwrap();
    let policy = shell_policy_for(&config, dir.path()).unwrap();
    let sandbox = policy.sandbox.as_deref().unwrap();
    assert_eq!(sandbox.mode, SandboxMode::Required);
    assert_eq!(sandbox.backend.as_deref(), Some("bwrap"));
    assert_eq!(sandbox.write_roots, Some(vec!["/ws/src".to_string()]));

    let off = parse_toml("[sandbox]\nenabled = false\n").unwrap();
    let policy = shell_policy_for(&off, dir.path()).unwrap();
    assert_eq!(policy.sandbox.as_deref().unwrap().mode, SandboxMode::Off);
}
