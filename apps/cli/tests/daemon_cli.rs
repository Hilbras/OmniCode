//! CLI `daemon` (hidden) and `web` argument surface (0025a).

use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_omnicode"))
        .args(args)
        .output()
        .expect("binary runs")
}

#[test]
fn daemon_hidden_and_web_help_parse() {
    let top = run(&["--help"]);
    assert!(top.status.success());
    let text = String::from_utf8_lossy(&top.stdout);
    assert!(text.contains("web"), "web command must be visible: {text}");
    assert!(
        !text.contains("Run the local daemon"),
        "daemon command must stay hidden: {text}"
    );

    let daemon = run(&["daemon", "--help"]);
    assert!(
        daemon.status.success(),
        "daemon --help failed: {}",
        String::from_utf8_lossy(&daemon.stderr)
    );
    let text = String::from_utf8_lossy(&daemon.stdout);
    assert!(text.contains("--host"), "{text}");
    assert!(text.contains("--port"), "{text}");

    let web = run(&["web", "--help"]);
    assert!(
        web.status.success(),
        "web --help failed: {}",
        String::from_utf8_lossy(&web.stderr)
    );
    let text = String::from_utf8_lossy(&web.stdout);
    assert!(text.contains("--no-open"), "{text}");
    assert!(text.contains("--host"), "{text}");
    assert!(text.contains("--port"), "{text}");
}

#[test]
fn web_with_empty_host_fails_without_starting() {
    let dir = tempfile::tempdir().expect("tempdir");
    let home = dir.path().join("home");
    let output = run(&[
        "--home",
        home.to_str().expect("utf8 home"),
        "web",
        "--host",
        "",
        "--no-open",
    ]);
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("daemon host must not be empty"), "{stderr}");
}
