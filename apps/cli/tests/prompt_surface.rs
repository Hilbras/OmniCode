//! Script-level prompt-surface gate test (spec 0042b): runs
//! `scripts/prompt_surface.mjs` against the real CLI binary in a temp dir.

use std::path::PathBuf;
use std::process::Command;

fn script_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts/prompt_surface.mjs")
}

fn run_script(out: &std::path::Path, check: bool) -> std::process::Output {
    let mut command = Command::new("node");
    command
        .arg(script_path())
        .arg("--out")
        .arg(out)
        .env("OMNICODE_BIN", env!("CARGO_BIN_EXE_omnicode"));
    if check {
        command.arg("--check");
    }
    command.output().expect("node script should run")
}

#[test]
fn script_writes_checks_and_reports_tampered_fixture_drift() {
    let dir = tempfile::tempdir().unwrap();
    let write = run_script(dir.path(), false);
    assert!(
        write.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&write.stdout),
        String::from_utf8_lossy(&write.stderr)
    );
    assert!(
        String::from_utf8_lossy(&write.stdout).contains("30 cases"),
        "stdout: {}",
        String::from_utf8_lossy(&write.stdout)
    );

    let pass = run_script(dir.path(), true);
    assert!(pass.status.success());
    assert!(String::from_utf8_lossy(&pass.stdout).contains("prompt surface ok"));

    // Tamper one fixture and re-run --check: non-zero exit + compact summary.
    let target = dir.path().join("tui.openai-code").join("tools.json");
    let mut content = std::fs::read_to_string(&target).unwrap();
    content.push_str(" \n");
    std::fs::write(&target, content).unwrap();
    let drift = run_script(dir.path(), true);
    assert!(!drift.status.success());
    let summary = format!(
        "{}{}",
        String::from_utf8_lossy(&drift.stdout),
        String::from_utf8_lossy(&drift.stderr)
    );
    assert!(summary.contains("prompt surface stale"), "{summary}");
    assert!(
        summary.contains("tui.openai-code/tools.json: differs"),
        "{summary}"
    );
}
