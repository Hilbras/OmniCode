//! CLI parity subcommands beyond sessions (spec 0027a): help surface,
//! future-wave stubs, `auth`, `mcp edit` and `web --log-level`.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_omnicode"))
        .arg("--home")
        .arg(home)
        .args(args)
        .env_remove("OMNICODE_HOME")
        .env_remove("OMNICODE_MANAGED_CONFIG")
        .output()
        .expect("binary runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

#[test]
fn help_lists_parity_subcommands_and_flags() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let top = run(home, &["--help"]);
    assert!(top.status.success());
    let text = stdout(&top);
    for command in [
        "provider",
        "auth",
        "fork",
        "export",
        "import",
        "apply",
        "import-apply",
        "rc",
        "acp",
        "app",
        "install-desktop",
        "migrate",
        "upgrade",
        "vis",
        "channels",
        "web",
        "mcp",
        "login",
    ] {
        assert!(
            text.contains(command),
            "`{command}` missing from --help:\n{text}"
        );
    }

    let provider = run(home, &["provider", "--help"]);
    assert!(provider.status.success());
    for sub in [
        "list",
        "add",
        "add-manual",
        "add-builtin",
        "catalog",
        "edit",
        "remove",
        "auth",
    ] {
        assert!(
            stdout(&provider).contains(sub),
            "{sub} missing:\n{}",
            stdout(&provider)
        );
    }

    let export = run(home, &["export", "--help"]);
    assert!(export.status.success());
    let export_help = stdout(&export);
    for flag in [
        "--debug",
        "--output",
        "--yes",
        "--include-blobs",
        "--no-include-global-log",
        "--encrypt",
    ] {
        assert!(export_help.contains(flag), "{flag} missing:\n{export_help}");
    }

    let mcp_edit = run(home, &["mcp", "edit", "--help"]);
    assert!(mcp_edit.status.success(), "{}", stderr(&mcp_edit));
    let mcp_help = stdout(&mcp_edit);
    for flag in [
        "--command",
        "--arg",
        "--url",
        "--transport",
        "--auth",
        "--bearer-env",
    ] {
        assert!(mcp_help.contains(flag), "{flag} missing:\n{mcp_help}");
    }

    let auth = run(home, &["auth", "--help"]);
    assert!(auth.status.success());
    for sub in ["status", "login", "logout"] {
        assert!(
            stdout(&auth).contains(sub),
            "{sub} missing:\n{}",
            stdout(&auth)
        );
    }
}

#[test]
fn future_wave_stubs_parse_and_exit_one_with_clear_message() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    for command in [
        "rc",
        "remote",
        "acp",
        "app",
        "install-desktop",
        "migrate",
        "upgrade",
        "vis",
        "channels",
    ] {
        let output = run(home, &[command]);
        assert_eq!(output.status.code(), Some(1), "{command}");
        let text = stderr(&output);
        assert!(
            text.contains("not available in this build yet"),
            "{command}: {text}"
        );
        let expected = if command == "remote" { "rc" } else { command };
        assert!(
            text.contains(&format!("`omnicode {expected}`")),
            "{command}: {text}"
        );
    }

    // `upgrade -y` parses the flag and still exits 1 with the stub message.
    let upgrade = run(home, &["upgrade", "-y"]);
    assert_eq!(upgrade.status.code(), Some(1));
    assert!(stderr(&upgrade).contains("not available in this build yet"));
}

#[test]
fn auth_status_login_and_logout_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();

    let initial = run(home, &["auth", "status"]);
    assert!(initial.status.success(), "{}", stderr(&initial));
    let text = stdout(&initial);
    assert!(text.contains("region:"), "{text}");
    assert!(text.contains("has_token: false"), "{text}");
    assert!(text.contains("has_api_key: false"), "{text}");
    assert!(
        text.contains("provider: managed:omnicode (not configured)"),
        "{text}"
    );

    let login = run(home, &["auth", "login", "--api-key", "sk-managed-test"]);
    assert!(login.status.success(), "{}", stderr(&login));
    let after = run(home, &["auth", "status"]);
    assert!(after.status.success());
    let text = stdout(&after);
    assert!(text.contains("has_api_key: true"), "{text}");
    assert!(
        text.contains("provider: managed:omnicode (configured)"),
        "{text}"
    );

    let logout = run(home, &["auth", "logout"]);
    assert!(logout.status.success(), "{}", stderr(&logout));
    let after_logout = run(home, &["auth", "status"]);
    assert!(
        stdout(&after_logout).contains("has_api_key: false"),
        "{}",
        stdout(&after_logout)
    );

    let bad_region = run(home, &["auth", "login", "--region", "bogus"]);
    assert_eq!(bad_region.status.code(), Some(1));
    assert!(
        stderr(&bad_region).contains("Invalid --region"),
        "{}",
        stderr(&bad_region)
    );
}

#[test]
fn mcp_edit_changes_stdio_and_remote_servers() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let added = run(
        home,
        &[
            "mcp",
            "add",
            "echo",
            "--command",
            "/bin/echo",
            "--arg",
            "hi",
        ],
    );
    assert!(added.status.success(), "{}", stderr(&added));

    // Edit stdio args only.
    let edited = run(home, &["mcp", "edit", "echo", "--arg", "bye"]);
    assert!(edited.status.success(), "{}", stderr(&edited));
    let list = run(home, &["mcp", "list"]);
    assert!(stdout(&list).contains("/bin/echo bye"), "{}", stdout(&list));

    // stdio-only flags without --url are rejected.
    let invalid = run(home, &["mcp", "edit", "echo", "--auth", "oauth"]);
    assert_eq!(invalid.status.code(), Some(1));
    assert!(
        stderr(&invalid).contains("need --url for stdio servers"),
        "{}",
        stderr(&invalid)
    );

    // Switch stdio -> remote HTTP with OAuth + bearer env.
    let to_remote = run(
        home,
        &[
            "mcp",
            "edit",
            "echo",
            "--url",
            "https://mcp.example.test/mcp",
            "--transport",
            "http",
            "--auth",
            "oauth",
            "--bearer-env",
            "MCP_TOKEN",
            "--allow-private-network",
        ],
    );
    assert!(to_remote.status.success(), "{}", stderr(&to_remote));
    let list = run(home, &["mcp", "list"]);
    let text = stdout(&list);
    assert!(text.contains("echo\thttp\t"), "{text}");
    assert!(
        text.contains("\toauth\thttps://mcp.example.test/mcp"),
        "{text}"
    );
    let config = std::fs::read_to_string(home.join("mcp.json")).expect("mcp.json");
    let value: Value = serde_json::from_str(&config).expect("valid json");
    let echo = &value["mcpServers"]["echo"];
    assert_eq!(echo["url"], "https://mcp.example.test/mcp");
    assert_eq!(echo["auth"], "oauth");
    assert_eq!(echo["bearer_token_env_var"], "MCP_TOKEN");
    assert_eq!(echo["allow_private_network"], true);

    // Switch HTTP -> SSE preserves the URL and auth.
    let to_sse = run(
        home,
        &[
            "mcp",
            "edit",
            "echo",
            "--url",
            "https://mcp.example.test/sse",
            "--transport",
            "sse",
        ],
    );
    assert!(to_sse.status.success(), "{}", stderr(&to_sse));
    let list = run(home, &["mcp", "list"]);
    assert!(stdout(&list).contains("echo\tsse\t"), "{}", stdout(&list));

    // Switch sse -> stdio with a command and args.
    let to_stdio = run(
        home,
        &["mcp", "edit", "echo", "--command", "/bin/cat", "--arg", "-"],
    );
    assert!(to_stdio.status.success(), "{}", stderr(&to_stdio));
    let list = run(home, &["mcp", "list"]);
    assert!(stdout(&list).contains("echo\tstdio\t"), "{}", stdout(&list));
    assert!(stdout(&list).contains("/bin/cat -"), "{}", stdout(&list));

    // Validation matrix.
    let no_change = run(home, &["mcp", "edit", "echo"]);
    assert_eq!(no_change.status.code(), Some(1));
    assert!(
        stderr(&no_change).contains("no changes provided"),
        "{}",
        stderr(&no_change)
    );
    let unknown = run(home, &["mcp", "edit", "missing", "--arg", "x"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(
        stderr(&unknown).contains("not found"),
        "{}",
        stderr(&unknown)
    );
    let both = run(
        home,
        &[
            "mcp",
            "edit",
            "echo",
            "--command",
            "x",
            "--url",
            "https://x.test",
        ],
    );
    assert_eq!(both.status.code(), Some(1));
    assert!(
        stderr(&both).contains("either --command or --url"),
        "{}",
        stderr(&both)
    );
    let arg_on_remote = run(
        home,
        &[
            "mcp",
            "edit",
            "echo",
            "--url",
            "https://x.test/mcp",
            "--arg",
            "oops",
        ],
    );
    assert_eq!(arg_on_remote.status.code(), Some(1));
    assert!(
        stderr(&arg_on_remote).contains("--arg applies to stdio"),
        "{}",
        stderr(&arg_on_remote)
    );
}

#[test]
fn web_log_level_validates_and_controls_debug_output() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();
    let help = run(home, &["web", "--help"]);
    assert!(help.status.success());
    assert!(stdout(&help).contains("--log-level"), "{}", stdout(&help));

    let invalid = run(home, &["web", "--log-level", "verbose", "--no-open"]);
    assert_eq!(invalid.status.code(), Some(2));
    assert!(
        stderr(&invalid).contains("invalid value"),
        "{}",
        stderr(&invalid)
    );

    // With an empty host the command fails before starting a listener; the
    // debug level emits a startup line ahead of the error.
    let debug = run(
        home,
        &["web", "--log-level", "debug", "--host", "", "--no-open"],
    );
    assert_eq!(debug.status.code(), Some(1));
    let text = stderr(&debug);
    assert!(text.contains("debug: starting web"), "{text}");
    assert!(text.contains("daemon host must not be empty"), "{text}");

    let quiet = run(home, &["web", "--host", "", "--no-open"]);
    assert_eq!(quiet.status.code(), Some(1));
    assert!(!stderr(&quiet).contains("debug:"), "{}", stderr(&quiet));
}
