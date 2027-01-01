//! CLI `provider` subcommands (spec 0027a): catalog, add/add-manual/
//! add-builtin, list, edit, auth and remove against a temp home.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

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

fn list_json(home: &Path) -> Value {
    let output = run(home, &["provider", "list", "--json"]);
    assert!(output.status.success(), "{}", stderr(&output));
    serde_json::from_slice(&output.stdout).expect("providers JSON")
}

fn provider<'a>(json: &'a Value, id: &str) -> &'a Value {
    json["providers"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == id))
        .unwrap_or_else(|| panic!("provider {id} missing from {json}"))
}

#[test]
fn catalog_lists_presets_and_add_builtin_configures_provider() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();

    let catalog = run(home, &["provider", "catalog", "list"]);
    assert!(catalog.status.success(), "{}", stderr(&catalog));
    let text = stdout(&catalog);
    assert!(text.contains("anthropic\t"), "{text}");
    assert!(text.contains("openai\t"), "{text}");

    let added = run(
        home,
        &[
            "provider",
            "add-builtin",
            "anthropic",
            "--api-key",
            "sk-test-123",
        ],
    );
    assert!(added.status.success(), "{}", stderr(&added));
    assert!(stdout(&added).contains("Added provider \"anthropic\""));

    let config = std::fs::read_to_string(home.join("config.toml")).expect("config written");
    assert!(config.contains("[providers.anthropic]"), "{config}");
    let creds = std::fs::read_to_string(home.join("credentials.json")).expect("credentials");
    assert!(creds.contains("sk-test-123"), "{creds}");
    assert!(creds.contains("anthropic"), "{creds}");

    let json = list_json(home);
    let row = provider(&json, "anthropic");
    assert_eq!(row["configured"], true);
    assert_eq!(row["has_key"], true);
    assert_eq!(row["preset"], true);
    assert_eq!(row["wire"], "anthropic");

    let table = run(home, &["provider", "list"]);
    assert!(table.status.success());
    assert!(
        stdout(&table).contains("anthropic\tconfigured\tkey\t"),
        "{}",
        stdout(&table)
    );

    // `provider catalog add` is the catalog alias of add-builtin.
    let second = run(
        home,
        &[
            "provider",
            "catalog",
            "add",
            "openai",
            "--models",
            "gpt-x,gpt-y",
        ],
    );
    assert!(second.status.success(), "{}", stderr(&second));
    let json = list_json(home);
    let openai = provider(&json, "openai");
    assert_eq!(openai["configured"], true);
    assert_eq!(openai["models"], serde_json::json!(["gpt-x", "gpt-y"]));
}

#[test]
fn add_manual_edit_auth_and_remove_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();

    let added = run(
        home,
        &[
            "provider",
            "add-manual",
            "acme",
            "--base-url",
            "https://api.acme.test/v1",
            "--wire",
            "openai-chat",
            "--auth",
            "bearer",
            "--models",
            "a,b",
        ],
    );
    assert!(added.status.success(), "{}", stderr(&added));
    let json = list_json(home);
    let acme = provider(&json, "acme");
    assert_eq!(acme["configured"], true);
    assert_eq!(acme["base_url"], "https://api.acme.test/v1");
    assert_eq!(acme["models"], serde_json::json!(["a", "b"]));
    assert_eq!(acme["has_key"], false);

    // `provider add` derives an id when none is given.
    let derived = run(
        home,
        &[
            "provider",
            "add",
            "--base-url",
            "https://api.derived.test/v1",
            "--wire",
            "openai-chat",
            "--auth",
            "bearer",
        ],
    );
    assert!(derived.status.success(), "{}", stderr(&derived));
    assert!(
        stdout(&derived).contains("Added provider"),
        "{}",
        stdout(&derived)
    );

    // Edit: endpoint, models and a stored key in one call.
    let edited = run(
        home,
        &[
            "provider",
            "edit",
            "acme",
            "--base-url",
            "https://api2.acme.test/v1",
            "--models",
            "c,d",
            "--api-key",
            "sk-edit",
        ],
    );
    assert!(edited.status.success(), "{}", stderr(&edited));
    let json = list_json(home);
    let acme = provider(&json, "acme");
    assert_eq!(acme["base_url"], "https://api2.acme.test/v1");
    assert_eq!(acme["models"], serde_json::json!(["c", "d"]));
    assert_eq!(acme["has_key"], true);

    // `provider auth` status, stdin key storage and removal.
    let status = run(home, &["provider", "auth", "acme"]);
    assert!(status.status.success(), "{}", stderr(&status));
    assert!(
        stdout(&status).contains("configured: yes"),
        "{}",
        stdout(&status)
    );
    assert!(
        stdout(&status).contains("has_key: yes"),
        "{}",
        stdout(&status)
    );

    let mut child = Command::new(env!("CARGO_BIN_EXE_omnicode"))
        .arg("--home")
        .arg(home)
        .args(["provider", "auth", "acme", "--api-key", "-"])
        .env_remove("OMNICODE_HOME")
        .env_remove("OMNICODE_MANAGED_CONFIG")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .as_mut()
        .expect("stdin")
        .write_all(b"sk-stdin\n")
        .unwrap();
    let piped = child.wait_with_output().unwrap();
    assert!(piped.status.success(), "{}", stderr(&piped));
    let creds = std::fs::read_to_string(home.join("credentials.json")).unwrap();
    assert!(creds.contains("sk-stdin"), "{creds}");

    let cleared = run(home, &["provider", "auth", "acme", "--remove"]);
    assert!(cleared.status.success(), "{}", stderr(&cleared));
    assert!(
        !std::fs::read_to_string(home.join("credentials.json"))
            .unwrap()
            .contains("sk-stdin"),
        "removed from the credential store"
    );
    let json = list_json(home);
    assert_eq!(provider(&json, "acme")["has_key"], false);

    let removed = run(home, &["provider", "remove", "acme"]);
    assert!(removed.status.success(), "{}", stderr(&removed));
    let again = run(home, &["provider", "remove", "acme"]);
    assert!(!again.status.success());
    assert_eq!(again.status.code(), Some(1));
}

#[test]
fn provider_validation_and_conflict_exit_codes() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path();

    let missing_url = run(home, &["provider", "add", "x"]);
    assert_eq!(missing_url.status.code(), Some(1));
    assert!(
        stderr(&missing_url).contains("--base-url"),
        "{}",
        stderr(&missing_url)
    );

    let bad_url = run(
        home,
        &["provider", "add-manual", "x", "--base-url", "not a url"],
    );
    assert_eq!(bad_url.status.code(), Some(1));

    let bad_wire = run(
        home,
        &[
            "provider",
            "add-manual",
            "x",
            "--base-url",
            "https://api.x.test/v1",
            "--wire",
            "bogus",
        ],
    );
    assert_eq!(bad_wire.status.code(), Some(1));
    assert!(
        stderr(&bad_wire).contains("wire must be one of"),
        "{}",
        stderr(&bad_wire)
    );

    let unknown_preset = run(home, &["provider", "add-builtin", "nope"]);
    assert_eq!(unknown_preset.status.code(), Some(1));
    assert!(
        stderr(&unknown_preset).contains("unknown provider preset"),
        "{}",
        stderr(&unknown_preset)
    );

    let unknown_auth = run(home, &["provider", "auth", "missing-provider"]);
    assert_eq!(unknown_auth.status.code(), Some(1));
    assert!(
        stderr(&unknown_auth).contains("unknown provider"),
        "{}",
        stderr(&unknown_auth)
    );

    // Editing an unknown provider fails without touching config.
    let unknown_edit = run(
        home,
        &["provider", "edit", "ghost", "--wire", "openai-chat"],
    );
    assert_eq!(unknown_edit.status.code(), Some(1));

    // clap conflicts: mutually exclusive flags exit 2.
    let conflict = run(
        home,
        &[
            "provider",
            "edit",
            "acme",
            "--api-key",
            "k",
            "--clear-api-key",
        ],
    );
    assert_eq!(conflict.status.code(), Some(2));
    let auth_conflict = run(
        home,
        &["provider", "auth", "acme", "--api-key", "k", "--remove"],
    );
    assert_eq!(auth_conflict.status.code(), Some(2));

    // No change flags is a typed error.
    let no_change = run(home, &["provider", "edit", "acme"]);
    assert_eq!(no_change.status.code(), Some(1));
    assert!(
        stderr(&no_change).contains("no changes provided"),
        "{}",
        stderr(&no_change)
    );
}
