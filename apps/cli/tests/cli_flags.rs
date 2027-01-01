//! Root CLI flag surface and conflict matrix (spec 0027b): parse matrix,
//! validation errors, hidden aliases, output-format env handling.

use std::process::{Command, Output};

fn run(home: &std::path::Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_omnicode"));
    command
        .arg("--home")
        .arg(home)
        .args(args)
        .env_remove("OMNICODE_HOME")
        .env_remove("OMNICODE_MANAGED_CONFIG")
        .env_remove("OMNICODE_MODEL_OUTPUT_FORMAT");
    for (key, value) in env {
        command.env(key, value);
    }
    command.output().expect("binary runs")
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

#[test]
fn help_lists_prompt_mode_flags_and_hides_aliases() {
    let dir = tempfile::tempdir().unwrap();
    let help = run(dir.path(), &["--help"], &[]);
    assert!(help.status.success());
    let text = stdout(&help);
    for flag in [
        "--session",
        "--continue",
        "--model",
        "--prompt",
        "--output-format",
        "--input-format",
        "--json-schema",
        "--yolo",
        "--auto",
        "--plan",
        "--skills-dir",
        "--add-dir",
        "--agent",
        "--agent-file",
    ] {
        assert!(text.contains(flag), "{flag} missing from --help:\n{text}");
    }
    for hidden in ["--resume", "--auto-approve"] {
        assert!(
            !text.contains(hidden),
            "{hidden} should be hidden from --help:\n{text}"
        );
    }
}

#[test]
fn validation_conflicts_exit_one_with_old_messages() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let cases: &[(&[&str], &str)] = &[
        (&["-p", "   "], "Prompt cannot be empty."),
        (
            &["-p", "x", "--yolo"],
            "Cannot combine --prompt with --yolo.",
        ),
        (
            &["-p", "x", "--yes"],
            "Cannot combine --prompt with --yolo.",
        ),
        (
            &["-p", "x", "--auto-approve"],
            "Cannot combine --prompt with --yolo.",
        ),
        (
            &["-p", "x", "--auto"],
            "Cannot combine --prompt with --auto.",
        ),
        (
            &["-p", "x", "--plan"],
            "Cannot combine --prompt with --plan.",
        ),
        (
            &["--output-format", "stream-json"],
            "Output format is only supported in prompt mode.",
        ),
        (
            &["--json-schema", "schema.json"],
            "--json-schema requires prompt mode (-p).",
        ),
        (
            &["-p", "hi", "--input-format", "text"],
            "Cannot combine --input-format with -p.",
        ),
        (
            &["-p", "hi", "-S"],
            "Cannot use --session without an id in prompt mode.",
        ),
        (
            &["-p", "hi", "--session", "", "--output-format", "text"],
            "Cannot use --session without an id in prompt mode.",
        ),
        (
            &["-p", "hi", "-S", "s-1", "-c"],
            "Cannot combine --continue, --session.",
        ),
        (&["-y", "--auto"], "Cannot combine --yolo with --auto."),
        (&["--yes", "--auto"], "Cannot combine --yolo with --auto."),
        (&["-m", "  ", "-p", "hi"], "Model cannot be empty."),
        (
            &["-p", "hi", "version"],
            "Prompt mode cannot be combined with a subcommand.",
        ),
        (
            &["-p", "hi", "--json-schema", "/nonexistent/schema.json"],
            "cannot read JSON schema",
        ),
    ];
    for (args, expected) in cases {
        let output = run(home, args, &[]);
        assert_eq!(
            output.status.code(),
            Some(1),
            "args {args:?}: {}",
            stderr(&output)
        );
        let text = stderr(&output);
        assert!(
            text.contains(expected),
            "args {args:?}: expected {expected:?} in {text:?}"
        );
    }
}

#[test]
fn clap_rejects_unknown_formats_and_out_of_mode_env() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();

    let output = run(home, &["-p", "hi", "--output-format", "xml"], &[]);
    assert_eq!(output.status.code(), Some(2));
    assert!(
        stderr(&output).contains("invalid value"),
        "{}",
        stderr(&output)
    );

    let input = run(home, &["--input-format", "yaml"], &[]);
    assert_eq!(input.status.code(), Some(2));

    let missing = run(home, &["-p", "hi", "--skills-dir"], &[]);
    assert_eq!(missing.status.code(), Some(2));

    let empty_schema = run(home, &["-p", "hi", "--json-schema", ""], &[]);
    assert_eq!(empty_schema.status.code(), Some(2));

    // Invalid env in prompt mode fails fast through the friendly error path.
    let env = run(
        home,
        &["-p", "hi"],
        &[("OMNICODE_MODEL_OUTPUT_FORMAT", "bogus")],
    );
    assert_eq!(env.status.code(), Some(1));
    assert!(
        stderr(&env).contains("Invalid OMNICODE_MODEL_OUTPUT_FORMAT value \"bogus\""),
        "{}",
        stderr(&env)
    );

    // Outside prompt mode the env var is ignored (no output-format error).
    let ignored = run(
        home,
        &["version"],
        &[("OMNICODE_MODEL_OUTPUT_FORMAT", "bogus")],
    );
    assert!(ignored.status.success(), "{}", stderr(&ignored));
    assert!(stdout(&ignored).contains("omnicode"));
}

#[test]
fn tui_flags_parse_and_reach_the_launch_path() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let skills = dir.path().join("skills");
    std::fs::create_dir_all(&skills).unwrap();

    let output = run(
        home,
        &[
            "--cwd",
            work.to_str().unwrap(),
            "--plan",
            "--skills-dir",
            skills.to_str().unwrap(),
            "--add-dir",
            skills.to_str().unwrap(),
            "-m",
            "local/test-model",
            "-S",
            "s-1",
        ],
        &[],
    );
    assert_eq!(output.status.code(), Some(1));
    let text = stderr(&output);
    assert!(
        text.contains("interactive TUI needs a terminal"),
        "flags should parse through to the TUI launch: {text}"
    );
}
