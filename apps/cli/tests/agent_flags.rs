//! CLI `--agent` / `--agent-file` argument parsing and conflict rules (0019d).

use std::process::Command;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_omnicode"))
        .args(args)
        .output()
        .expect("binary runs")
}

fn stderr(output: &std::process::Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

#[test]
fn agent_and_agent_file_conflicts_and_validation() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let home_arg = home.display().to_string();

    let both = run(&[
        "--home",
        &home_arg,
        "--agent",
        "coder",
        "--agent-file",
        "a.md",
        "version",
    ]);
    assert!(!both.status.success());
    assert!(
        stderr(&both).contains("Cannot combine --agent with --agent-file"),
        "{}",
        stderr(&both)
    );

    let session = run(&[
        "--home",
        &home_arg,
        "--agent",
        "coder",
        "--session",
        "s-1",
        "version",
    ]);
    assert!(!session.status.success());
    assert!(
        stderr(&session).contains("Cannot combine --agent/--agent-file with --session/--continue"),
        "{}",
        stderr(&session)
    );

    let cont = run(&[
        "--home",
        &home_arg,
        "--agent-file",
        "a.md",
        "--continue",
        "version",
    ]);
    assert!(!cont.status.success());
    assert!(
        stderr(&cont).contains("Cannot combine --agent/--agent-file with --session/--continue"),
        "{}",
        stderr(&cont)
    );

    let bad_name = run(&["--home", &home_arg, "--agent", "Bad_Name", "version"]);
    assert!(!bad_name.status.success());
    assert!(
        stderr(&bad_name).contains("kebab-case"),
        "{}",
        stderr(&bad_name)
    );

    let missing_path = dir.path().join("missing.md");
    let missing = run(&[
        "--home",
        &home_arg,
        "--agent-file",
        &missing_path.display().to_string(),
        "version",
    ]);
    assert!(!missing.status.success());
    assert!(
        stderr(&missing).contains("Invalid agent file"),
        "{}",
        stderr(&missing)
    );

    let ok = run(&["--home", &home_arg, "--agent", "coder", "version"]);
    assert!(ok.status.success(), "{}", stderr(&ok));
    assert!(String::from_utf8_lossy(&ok.stdout).contains("omnicode"));

    let agent_file = dir.path().join("reviewer.md");
    std::fs::write(
        &agent_file,
        "---\nname: reviewer\ndescription: Reviews code\ntools: [Read]\n---\nReview body\n",
    )
    .unwrap();
    let ok_file = run(&[
        "--home",
        &home_arg,
        "--agent-file",
        &agent_file.display().to_string(),
        "version",
    ]);
    assert!(ok_file.status.success(), "{}", stderr(&ok_file));
}
