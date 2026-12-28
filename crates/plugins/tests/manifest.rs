//! Manifest validation matrix (spec 0024b): valid, executable rejected,
//! permissions denied, engines mismatch, path escapes and diagnostics.

use std::fs;

use omnicode_plugins::{
    load_manifest, manifest_path, plugin_hook_def, valid_plugin_name, validate_manifest_value,
};
use serde_json::json;

fn write(root: &std::path::Path, rel: &str, text: &str) {
    let path = root.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

fn valid_manifest() -> serde_json::Value {
    json!({
        "name": "demo-plugin",
        "version": "1.0.0",
        "description": "Demo",
        "engines": {"omnicode": ">=0.1.0"},
        "permissions": ["hooks", "commands", "mcpServers"],
        "skills": "./skills",
        "agents": "./agents",
        "commands": "./commands",
        "instructions": ["Be helpful.", "./EXTRA.md"],
        "hooks": [{
            "event": "PreToolUse",
            "matcher": "Bash",
            "command": "./hooks/check.sh",
            "timeout": 5
        }],
        "mcpServers": {
            "demo": {"command": "./bin/server", "args": ["--stdio"]}
        }
    })
}

fn fixture() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    fs::create_dir_all(root.join("skills/demo-skill")).unwrap();
    fs::write(
        root.join("skills/demo-skill/SKILL.md"),
        "---\nname: demo-skill\ndescription: Demo skill\n---\n\n# Demo\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("agents")).unwrap();
    fs::write(
        root.join("agents/reviewer.md"),
        "---\nname: reviewer\ndescription: Reviews code\n---\n\nReview carefully.\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("commands")).unwrap();
    fs::write(
        root.join("commands/report.md"),
        "---\ndescription: Make a report\n---\n\nReport on $ARGUMENTS.\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("bin")).unwrap();
    fs::write(root.join("bin/server"), "#!/bin/sh\nexit 0\n").unwrap();
    fs::create_dir_all(root.join("hooks")).unwrap();
    fs::write(root.join("hooks/check.sh"), "#!/bin/sh\nexit 0\n").unwrap();
    write(&root, "EXTRA.md", "Extra instructions.\n");
    write(
        &root,
        "omnicode.plugin.json",
        &serde_json::to_string_pretty(&valid_manifest()).unwrap(),
    );
    (dir, root)
}

#[test]
fn valid_manifest_resolves_all_surfaces() {
    let (dir, root) = fixture();
    assert_eq!(
        manifest_path(&root).unwrap(),
        dir.path().join("omnicode.plugin.json")
    );
    let validated = load_manifest(&root, "0.1.0").unwrap();
    assert_eq!(validated.manifest.name, "demo-plugin");
    assert_eq!(validated.skills.len(), 1);
    assert_eq!(validated.agents.len(), 1);
    assert_eq!(validated.commands.len(), 1);
    assert_eq!(validated.mcp_servers.len(), 1);
    assert_eq!(validated.hooks.len(), 1);
    assert_eq!(validated.instruction_texts.len(), 2);
    assert!(validated.instruction_texts[0].contains("Be helpful"));
    assert!(validated.instruction_texts[1].contains("Extra instructions"));

    // Nested fallback location works when the root manifest is absent.
    fs::remove_file(root.join("omnicode.plugin.json")).unwrap();
    write(
        &root,
        ".omnicode-plugin/plugin.json",
        &serde_json::to_string_pretty(&valid_manifest()).unwrap(),
    );
    let validated = load_manifest(&root, "0.1.0").unwrap();
    assert_eq!(validated.manifest.name, "demo-plugin");

    // Missing manifest is a clear path error.
    fs::remove_file(root.join(".omnicode-plugin/plugin.json")).unwrap();
    let err = load_manifest(&root, "0.1.0").unwrap_err().to_string();
    assert!(err.contains("missing manifest"), "{err}");
    let _ = dir;
}

#[test]
fn executable_fields_are_rejected() {
    for field in ["tools", "apps", "inject", "bootstrap"] {
        let dir = tempfile::tempdir().unwrap();
        let mut manifest = valid_manifest();
        manifest[field] = json!(["evil"]);
        let path = dir.path().join("omnicode.plugin.json");
        let err = validate_manifest_value(dir.path(), &path, &manifest, "0.1.0")
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(field) && err.contains("executable field"),
            "field {field}: {err}"
        );
    }
}

#[test]
fn permissions_are_required_per_executable_surface() {
    for (field, value) in [
        ("hooks", json!([{"event": "Stop", "command": "true"}])),
        ("commands", json!(["./commands"])),
        ("mcpServers", json!({"srv": {"command": "true"}})),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut manifest = valid_manifest();
        manifest["permissions"] = json!([]);
        manifest["hooks"] = json!([]);
        manifest["commands"] = json!([]);
        manifest["mcpServers"] = json!({});
        manifest[field] = value;
        let path = dir.path().join("omnicode.plugin.json");
        let err = validate_manifest_value(dir.path(), &path, &manifest, "0.1.0")
            .unwrap_err()
            .to_string();
        assert!(
            err.contains(field) && err.contains("does not declare"),
            "field {field}: {err}"
        );
    }

    // Unknown permission names are rejected too.
    let dir = tempfile::tempdir().unwrap();
    let mut manifest = valid_manifest();
    manifest["permissions"] = json!(["hooks", "network"]);
    let path = dir.path().join("omnicode.plugin.json");
    let err = validate_manifest_value(dir.path(), &path, &manifest, "0.1.0")
        .unwrap_err()
        .to_string();
    assert!(err.contains("unknown permission 'network'"), "{err}");
}

#[test]
fn engines_and_names_and_unknown_fields_are_checked() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("omnicode.plugin.json");

    let mut manifest = valid_manifest();
    manifest["engines"] = json!({"omnicode": ">=9.0.0"});
    let err = validate_manifest_value(dir.path(), &path, &manifest, "0.1.0")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("engines.omnicode") && err.contains("requires"),
        "{err}"
    );

    let mut manifest = valid_manifest();
    manifest["engines"] = json!({"omnicode": "not-semver"});
    assert!(
        validate_manifest_value(dir.path(), &path, &manifest, "0.1.0")
            .unwrap_err()
            .to_string()
            .contains("invalid semver range")
    );

    let mut manifest = valid_manifest();
    manifest["name"] = json!("Bad Name");
    let err = validate_manifest_value(dir.path(), &path, &manifest, "0.1.0")
        .unwrap_err()
        .to_string();
    assert!(err.contains("name") && err.contains("must match"), "{err}");

    let mut manifest = valid_manifest();
    manifest["unknownField"] = json!(1);
    let err = validate_manifest_value(dir.path(), &path, &manifest, "0.1.0")
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("unknownField") || err.contains("unknown field"),
        "{err}"
    );

    let mut manifest = valid_manifest();
    manifest["version"] = json!("one");
    assert!(
        validate_manifest_value(dir.path(), &path, &manifest, "0.1.0")
            .unwrap_err()
            .to_string()
            .contains("semver")
    );
    assert!(valid_plugin_name("demo-plugin"));
    assert!(valid_plugin_name("a"));
    assert!(!valid_plugin_name(""));
    assert!(!valid_plugin_name("Upper"));
    assert!(!valid_plugin_name("../escape"));
}

#[test]
fn paths_cannot_escape_plugin_root() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("plugin");
    fs::create_dir_all(&root).unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir_all(&outside).unwrap();
    fs::write(outside.join("SKILL.md"), "x").unwrap();
    let mut manifest = valid_manifest();
    manifest["skills"] = json!(["../outside"]);
    let err = validate_manifest_value(
        &root,
        &root.join("omnicode.plugin.json"),
        &manifest,
        "0.1.0",
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("start with './'"), "{err}");

    let mut manifest = valid_manifest();
    manifest["skills"] = json!(["./link"]);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
    #[cfg(unix)]
    {
        let err = validate_manifest_value(
            &root,
            &root.join("omnicode.plugin.json"),
            &manifest,
            "0.1.0",
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("escapes the plugin root"), "{err}");
    }
}

#[test]
fn plugin_hook_def_applies_plugin_cwd_and_env() {
    let (_dir, root) = fixture();
    let validated = load_manifest(&root, "0.1.0").unwrap();
    let def = plugin_hook_def(
        std::path::Path::new("/home/u"),
        &validated.root,
        &validated.hooks[0],
    )
    .unwrap();
    assert_eq!(def.event, omnicode_hooks::HookEvent::PreToolUse);
    assert_eq!(def.matcher.as_deref(), Some("Bash"));
    assert_eq!(def.cwd.as_deref(), Some(validated.root.as_path()));
    assert_eq!(
        def.env.get("OMNICODE_PLUGIN_ROOT").map(String::as_str),
        Some(validated.root.display().to_string().as_str())
    );
    assert_eq!(
        def.env.get("OMNICODE_HOME").map(String::as_str),
        Some("/home/u")
    );
}
