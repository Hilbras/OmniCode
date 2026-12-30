//! Stdio LSP integration tests over the fake Python JSON-RPC server:
//! handshake, didOpen/didChange, diagnostics, hover/definition/references,
//! symbols, pool reuse, timeout/cancel, shutdown and typed unavailable errors.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use omnicode_lsp::{LspConfig, LspError, LspPool, ServerConfig};
use serde_json::Value;

fn fake_server_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fake_lsp.py")
}

fn toml_string(value: &Path) -> String {
    let text = value
        .display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('"', "\\\"");
    format!("\"{text}\"")
}

fn write_fake_config(workspace: &Path, log_path: &Path, extra: &str) {
    let config_dir = workspace.join(".omnicode");
    std::fs::create_dir_all(&config_dir).unwrap();
    let script = fake_server_path();
    let toml = format!(
        "request_timeout_ms = 3000\ndiagnostics_timeout_ms = 1000\n\n[servers.rust]\ncommand = \"python3\"\nargs = [{}]\nenv = {{ FAKE_LSP_LOG = {} }}\ninitialization_options = {{ opt = 1 }}\n{extra}",
        toml_string(&script),
        toml_string(log_path),
    );
    std::fs::write(config_dir.join("lsp.toml"), toml).unwrap();
}

fn read_log(path: &Path) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

fn wait_for_log(path: &Path, event: &str, timeout: Duration) -> Vec<Value> {
    let deadline = Instant::now() + timeout;
    loop {
        let entries = read_log(path);
        if entries.iter().any(|entry| entry["event"] == event) {
            return entries;
        }
        if Instant::now() >= deadline {
            return entries;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn fixture() -> (tempfile::TempDir, PathBuf, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path().to_path_buf();
    std::fs::create_dir_all(workspace.join("src")).unwrap();
    std::fs::write(workspace.join("Cargo.toml"), "[package]\nname = \"demo\"\n").unwrap();
    let file = workspace.join("src/lib.rs");
    std::fs::write(&file, "// ERROR\n// TODO\n").unwrap();
    let log = workspace.join("fake-lsp.log");
    write_fake_config(&workspace, &log, "");
    (dir, workspace, file, log)
}

#[test]
fn fake_server_diagnostics_sync_operations_and_pool_reuse() {
    let (_dir, workspace, file, log) = fixture();
    let pool = LspPool::new(&workspace);

    let diagnostics = pool.diagnostics(&file, None).unwrap();
    assert_eq!(diagnostics.server, "rust");
    assert_eq!(diagnostics.language, "rust");
    assert_eq!(diagnostics.count, 2);
    assert!(!diagnostics.truncated);
    assert_eq!(
        diagnostics.text,
        "Diagnostics for src/lib.rs (2):\n  1:1 error: fake error [fake E1]\n  2:1 warning: fake todo [fake W1]"
    );
    assert_eq!(pool.live_clients(), 1);

    // initialize handshake details and automatic response to a server request.
    let entries = wait_for_log(&log, "config_response", Duration::from_secs(2));
    let init = entries
        .iter()
        .find(|entry| entry["event"] == "initialize")
        .expect("initialize logged");
    assert_eq!(init["init_options"], serde_json::json!({"opt": 1}));
    assert_eq!(init["client"], "omnicode");
    assert!(init["root_uri"].as_str().unwrap().starts_with("file://"));
    let config_response = entries
        .iter()
        .find(|entry| entry["event"] == "config_response")
        .expect("workspace/configuration response logged");
    assert_eq!(config_response["result"], serde_json::json!([null, null]));
    assert!(entries.iter().any(|entry| entry["event"] == "initialized"));

    let hover = pool.hover(&file, 0, 4, None).unwrap();
    assert_eq!(hover.count, 1);
    assert_eq!(
        hover.text,
        "Hover at src/lib.rs:1:5 (rust):\nhover rust v1 at 0:4"
    );
    let none = pool.hover(&file, 99, 0, None).unwrap();
    assert_eq!(none.text, "No hover information at src/lib.rs:100:1.");
    assert_eq!(none.count, 0);

    // Editing the file sends didChange (version 2, full text) and clears diagnostics.
    std::fs::write(&file, "// FIXED\n").unwrap();
    let hover_v2 = pool.hover(&file, 0, 0, None).unwrap();
    assert_eq!(
        hover_v2.text,
        "Hover at src/lib.rs:1:1 (rust):\nhover rust v2 at 0:0"
    );
    let cleared = pool.diagnostics(&file, None).unwrap();
    assert_eq!(cleared.count, 0);
    assert_eq!(cleared.text, "No diagnostics reported for src/lib.rs.");

    let definition = pool.definition(&file, 0, 0, None).unwrap();
    assert_eq!(definition.count, 1);
    assert_eq!(
        definition.text,
        "Definitions for src/lib.rs:1:1 (1):\n  src/lib.rs:3:4"
    );
    let no_def = pool.definition(&file, 98, 0, None).unwrap();
    assert_eq!(no_def.text, "No definition found at src/lib.rs:99:1.");

    let references = pool.references(&file, 0, 0, None).unwrap();
    assert_eq!(references.count, 2);
    assert_eq!(
        references.text,
        "References for src/lib.rs:1:1 (2):\n  src/lib.rs:1:1\n  src/other.rs:7:3"
    );

    let symbols = pool.document_symbols(&file, None).unwrap();
    assert_eq!(symbols.count, 2);
    assert_eq!(
        symbols.text,
        "Document symbols for src/lib.rs (2):\n  Widget [struct] 2:7 - struct\n    run [function] 3:7"
    );

    let workspace_symbols = pool.workspace_symbols("main", Some(&file), None).unwrap();
    assert_eq!(workspace_symbols.server, "rust");
    assert_eq!(workspace_symbols.count, 1);
    assert_eq!(
        workspace_symbols.text,
        "Workspace symbols for \"main\" (1):\n  main [function] src/main.rs:5:1 (in app)"
    );
    let none_symbols = pool.workspace_symbols("none", Some(&file), None).unwrap();
    assert_eq!(
        none_symbols.text,
        "No workspace symbols found for query \"none\"."
    );
    // Without a path, Cargo.toml at the workspace root selects the rust server.
    let detected = pool.workspace_symbols("main", None, None).unwrap();
    assert_eq!(detected.server, "rust");
    assert!(detected.text.contains("src/main.rs:5:1"));

    let entries = read_log(&log);
    let initializes = entries
        .iter()
        .filter(|entry| entry["event"] == "initialize")
        .count();
    assert_eq!(initializes, 1, "pool must reuse the live client");
    let opens = entries
        .iter()
        .filter(|entry| entry["event"] == "didOpen")
        .count();
    let changes = entries
        .iter()
        .filter(|entry| entry["event"] == "didChange")
        .count();
    assert_eq!(opens, 1);
    assert_eq!(changes, 1);
    let refs_log = entries
        .iter()
        .find(|entry| entry["event"] == "references")
        .unwrap();
    assert_eq!(refs_log["include_declaration"], true);
    let open_log = entries
        .iter()
        .find(|entry| entry["event"] == "didOpen")
        .unwrap();
    assert_eq!(open_log["language_id"], "rust");
    let change_log = entries
        .iter()
        .find(|entry| entry["event"] == "didChange")
        .unwrap();
    assert_eq!(change_log["version"], 2);

    pool.shutdown();
    assert_eq!(pool.live_clients(), 0);
    let entries = wait_for_log(&log, "exit", Duration::from_secs(2));
    assert!(entries.iter().any(|entry| entry["event"] == "shutdown"));
    assert!(entries.iter().any(|entry| entry["event"] == "exit"));
}

#[test]
fn timeout_sends_cancel_and_typed_unavailable_errors() {
    // Unsupported extension and missing project markers.
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.txt"), "hello").unwrap();
    let empty_pool = LspPool::with_config(dir.path(), LspConfig::default());
    let err = empty_pool
        .diagnostics(&dir.path().join("notes.txt"), None)
        .unwrap_err();
    assert!(err.is_unavailable());
    assert!(
        err.to_string()
            .contains("no language server is configured for .txt files"),
        "{err}"
    );
    assert!(matches!(
        empty_pool.workspace_symbols("x", None, None),
        Err(LspError::NoWorkspaceServer { .. })
    ));

    // Invalid project config and disabled server are typed config/unavailable errors.
    let bad_dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(bad_dir.path().join(".omnicode")).unwrap();
    std::fs::create_dir_all(bad_dir.path().join("src")).unwrap();
    let bad_file = bad_dir.path().join("src/lib.rs");
    std::fs::write(&bad_file, "fn main() {}\n").unwrap();
    std::fs::write(
        bad_dir.path().join(".omnicode/lsp.toml"),
        "request_timeout_ms = 0\n",
    )
    .unwrap();
    let bad_pool = LspPool::new(bad_dir.path());
    let err = bad_pool.diagnostics(&bad_file, None).unwrap_err();
    assert!(matches!(err, LspError::Config(_)), "{err}");
    std::fs::write(
        bad_dir.path().join(".omnicode/lsp.toml"),
        "[servers.rust]\ndisabled = true\n",
    )
    .unwrap();
    let disabled_pool = LspPool::new(bad_dir.path());
    let err = disabled_pool.diagnostics(&bad_file, None).unwrap_err();
    assert!(err.is_unavailable());
    assert!(err.to_string().contains("`rust` is disabled"), "{err}");

    // Missing command -> typed unavailable.
    std::fs::write(
        bad_dir.path().join(".omnicode/lsp.toml"),
        "[servers.rust]\ncommand = \"omnicode-lsp-missing-binary\"\n",
    )
    .unwrap();
    let missing_pool = LspPool::new(bad_dir.path());
    let err = missing_pool.diagnostics(&bad_file, None).unwrap_err();
    assert!(err.is_unavailable());
    assert!(err.to_string().contains("is not available"), "{err}");
    assert!(
        err.to_string().contains("command not found on PATH"),
        "{err}"
    );

    // Slow request times out quickly and emits $/cancelRequest.
    let (_dir, workspace, file, log) = fixture();
    let pool = LspPool::new(&workspace);
    let started = Instant::now();
    let err = pool
        .workspace_symbols("__slow__", Some(&file), Some(100))
        .unwrap_err();
    assert_eq!(
        err,
        LspError::Timeout {
            method: "workspace/symbol".into(),
            timeout_ms: 100
        }
    );
    assert!(started.elapsed() < Duration::from_millis(700));
    let entries = wait_for_log(&log, "cancel", Duration::from_secs(1));
    let cancel = entries
        .iter()
        .find(|entry| entry["event"] == "cancel")
        .expect("cancel notification logged");
    assert!(cancel["id"].as_i64().is_some());
    pool.shutdown();
    assert_eq!(pool.live_clients(), 0);
}

#[test]
fn direct_client_shutdown_exits_child_process() {
    let (_dir, workspace, _file, log) = fixture();
    let config = LspConfig::load(&workspace).unwrap();
    let resolved = config
        .resolve_for_path(&workspace.join("src/lib.rs"), &workspace)
        .unwrap();
    let client =
        omnicode_lsp::LspClient::start(&resolved.server, &resolved.root, Duration::from_secs(3))
            .unwrap();
    assert!(client.has_child());
    assert_eq!(client.config().id, "rust");
    client.shutdown(Duration::from_millis(500));
    assert!(!client.has_child());
    let entries = wait_for_log(&log, "exit", Duration::from_secs(2));
    assert!(entries.iter().any(|entry| entry["event"] == "shutdown"));
    assert!(entries.iter().any(|entry| entry["event"] == "exit"));
}

#[test]
fn custom_config_server_can_be_added_and_selected() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("proj")).unwrap();
    std::fs::write(dir.path().join("proj/go.mod"), "module x\n").unwrap();
    let log = dir.path().join("go.log");
    let script = fake_server_path();
    let toml = format!(
        "diagnostics_timeout_ms = 1000\n[servers.go]\ncommand = \"python3\"\nargs = [{}]\nextensions = [\".go\"]\nroot_markers = [\"go.mod\"]\nenv = {{ FAKE_LSP_LOG = {} }}\n",
        toml_string(&script),
        toml_string(&log)
    );
    let config = LspConfig::from_toml(&toml).unwrap();
    let file = dir.path().join("proj/main.go");
    std::fs::write(&file, "TODO\n").unwrap();
    let pool = LspPool::with_config(dir.path(), config);
    let out = pool.diagnostics(&file, None).unwrap();
    assert_eq!(out.server, "go");
    assert_eq!(out.language, "go");
    assert!(out.text.contains("fake todo"), "{}", out.text);
    pool.shutdown();
    let _ = ServerConfig::new("x", "y", &[], &["z"], &[]);
}
