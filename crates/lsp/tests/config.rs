//! Config defaults, project overrides and root/language resolution tests.

use std::path::Path;

use omnicode_lsp::{LspConfig, LspError};

#[test]
fn defaults_cover_rust_typescript_and_python() {
    let config = LspConfig::default();
    assert_eq!(config.servers["rust"].command, "rust-analyzer");
    assert_eq!(
        config.servers["typescript"].command,
        "typescript-language-server"
    );
    assert_eq!(config.servers["typescript"].args, ["--stdio"]);
    assert_eq!(config.servers["python"].command, "pyright-langserver");
    assert_eq!(config.servers["python"].args, ["--stdio"]);
    assert_eq!(
        config.servers["typescript"].language_id("tsx"),
        "typescriptreact"
    );
    assert_eq!(config.servers["typescript"].language_id("js"), "javascript");
    assert_eq!(config.servers["rust"].language_id("rs"), "rust");
}

#[test]
fn overrides_merge_disable_add_and_reject_bad_config() {
    let config = LspConfig::from_toml(
        r#"
request_timeout_ms = 5000
diagnostics_timeout_ms = 250
[servers.rust]
command = "/opt/rust-analyzer"
args = ["--stdio"]
env = { RA_LOG = "info" }
[servers.python]
disabled = true
[servers.go]
command = "gopls"
extensions = [".GO"]
root_markers = ["go.mod"]
language_ids = { go = "go" }
"#,
    )
    .unwrap();
    assert_eq!(config.request_timeout_ms, 5000);
    assert_eq!(config.diagnostics_timeout_ms, 250);
    assert_eq!(config.servers["rust"].command, "/opt/rust-analyzer");
    assert_eq!(config.servers["rust"].env["RA_LOG"], "info");
    assert!(config.servers["python"].disabled);
    assert_eq!(config.servers["go"].extensions, ["go"]);
    let resolved = config
        .resolve_for_path(Path::new("/w/main.go"), Path::new("/w"))
        .unwrap();
    assert_eq!(resolved.server.id, "go");
    assert_eq!(resolved.language_id, "go");

    let missing = LspConfig::from_toml("[servers.go]\ncommand = \"gopls\"\n").unwrap_err();
    assert!(matches!(missing, LspError::Config(_)));
    let unknown = LspConfig::from_toml("nope = 1\n").unwrap_err();
    assert!(matches!(unknown, LspError::Config(_)));
    let zero = LspConfig::from_toml("request_timeout_ms = 0\n").unwrap_err();
    assert!(matches!(zero, LspError::Config(_)));
}

#[test]
fn resolve_uses_nearest_root_marker_and_typed_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let workspace = dir.path();
    std::fs::create_dir_all(workspace.join("nested/src")).unwrap();
    std::fs::write(
        workspace.join("nested/Cargo.toml"),
        "[package]\nname = \"x\"\n",
    )
    .unwrap();
    let file = workspace.join("nested/src/lib.rs");
    let config = LspConfig::default();
    let resolved = config.resolve_for_path(&file, workspace).unwrap();
    assert_eq!(resolved.server.id, "rust");
    assert_eq!(resolved.root, workspace.join("nested"));
    assert_eq!(resolved.language_id, "rust");
    let fallback = config
        .resolve_for_path(&workspace.join("other.rs"), workspace)
        .unwrap();
    assert_eq!(fallback.root, workspace);

    let unsupported = config
        .resolve_for_path(&workspace.join("notes.txt"), workspace)
        .unwrap_err();
    assert!(unsupported.is_unavailable());
    assert!(
        unsupported
            .to_string()
            .contains("no language server is configured for .txt")
    );

    let mut disabled = LspConfig::default();
    disabled.servers.get_mut("rust").unwrap().disabled = true;
    let err = disabled
        .resolve_for_path(&workspace.join("lib.rs"), workspace)
        .unwrap_err();
    assert!(err.to_string().contains("`rust` is disabled"));

    std::fs::write(workspace.join("Cargo.toml"), "[package]\nname = \"root\"\n").unwrap();
    let ws = config.resolve_for_workspace(workspace).unwrap();
    assert_eq!(ws.server.id, "rust");
    let empty = tempfile::tempdir().unwrap();
    assert!(matches!(
        config.resolve_for_workspace(empty.path()),
        Err(LspError::NoWorkspaceServer { .. })
    ));
}
