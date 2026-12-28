//! Install/upgrade/uninstall, enabled list, commands and contributions
//! (spec 0024b).

use std::fs;

use omnicode_plugins::{
    InstalledState, build_contributions, contributions_for, enabled_ids, install_local,
    load_manifest, set_enabled, uninstall,
};

fn write_fixture(root: &std::path::Path, name: &str) {
    fs::create_dir_all(root.join("skills/using-demo")).unwrap();
    fs::write(
        root.join("skills/using-demo/SKILL.md"),
        "---\nname: using-demo\ndescription: Demo workflow\n---\n\n# Demo\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("agents")).unwrap();
    fs::write(
        root.join("agents/reviewer.md"),
        "---\nname: reviewer\ndescription: Reviews code\n---\n\nReview.\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("commands")).unwrap();
    fs::write(
        root.join("commands/report.md"),
        "---\ndescription: Make a report\n---\n\nReport on $ARGUMENTS.\n",
    )
    .unwrap();
    fs::write(root.join("commands/plain.md"), "Just do the thing.\n").unwrap();
    fs::write(
        root.join("omnicode.plugin.json"),
        serde_json::json!({
            "name": name,
            "version": "1.0.0",
            "description": "Demo plugin",
            "permissions": ["hooks", "commands"],
            "skills": "./skills",
            "agents": "./agents",
            "commands": "./commands",
            "instructions": ["Plugin instruction block."],
            "hooks": [{
                "event": "PostToolUse",
                "matcher": "Write",
                "command": "./hook.sh",
                "timeout": 5
            }]
        })
        .to_string(),
    )
    .unwrap();
    fs::write(root.join("hook.sh"), "#!/bin/sh\nexit 0\n").unwrap();
}

#[test]
fn install_upgrade_disable_uninstall_and_contributions() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let src = dir.path().join("src-plugin");
    fs::create_dir_all(&home).unwrap();
    write_fixture(&src, "demo-plugin");

    let validated = install_local(&home, &src, "0.1.0").unwrap();
    assert_eq!(validated.manifest.name, "demo-plugin");
    assert!(
        home.join("plugins/managed/demo-plugin/omnicode.plugin.json")
            .is_file()
    );

    let state = InstalledState::load(&home).unwrap();
    assert!(state.plugins.contains_key("demo-plugin"));
    assert!(state.plugins["demo-plugin"].enabled);

    let config = omnicode_config::Config::default();
    let contrib = contributions_for(&home, &config);
    assert_eq!(contrib.manifests.len(), 1);
    assert_eq!(contrib.skill_dirs.len(), 1);
    assert_eq!(contrib.agent_dirs.len(), 1);
    assert_eq!(contrib.commands.len(), 2);
    assert_eq!(contrib.hooks.len(), 1);
    assert!(
        contrib
            .instruction_text
            .contains("Plugin instruction block.")
    );
    assert!(contrib.diagnostics.is_empty(), "{:?}", contrib.diagnostics);

    // Command rendering: $ARGUMENTS substitution and append fallback.
    let report = contrib.find_command("demo-plugin:report").unwrap();
    assert_eq!(report.description, "Make a report");
    assert_eq!(report.render(" TSLA "), "Report on TSLA.");
    let plain = contrib.find_command("plain").unwrap();
    assert_eq!(plain.description, "Just do the thing.");
    assert_eq!(plain.render("now"), "Just do the thing.\n\nARGUMENTS: now");
    assert_eq!(plain.render(""), "Just do the thing.");
    assert!(contrib.find_command("missing").is_none());

    // Disable removes every contribution.
    set_enabled(&home, "demo-plugin", false).unwrap();
    let contrib = contributions_for(&home, &config);
    assert!(contrib.is_empty());
    assert!(contrib.commands.is_empty());
    assert!(contrib.hooks.is_empty());
    assert!(contrib.instruction_text.is_empty());

    // Config allow/deny lists win over installed state.
    set_enabled(&home, "demo-plugin", true).unwrap();
    let mut denied = config.clone();
    denied.plugins.disabled = vec!["demo-plugin".into()];
    assert!(contributions_for(&home, &denied).is_empty());
    let mut allow = config.clone();
    allow.plugins.enabled = vec!["other".into()];
    assert!(contributions_for(&home, &allow).is_empty());
    allow.plugins.enabled = vec!["demo-plugin".into()];
    assert_eq!(contributions_for(&home, &allow).manifests.len(), 1);

    // Upgrade replaces the managed copy and version.
    fs::write(
        src.join("omnicode.plugin.json"),
        serde_json::json!({
            "name": "demo-plugin",
            "version": "2.0.0",
            "permissions": ["commands"],
            "commands": "./commands",
            "instructions": ["Updated instructions."]
        })
        .to_string(),
    )
    .unwrap();
    let upgraded = install_local(&home, &src, "0.1.0").unwrap();
    assert_eq!(upgraded.manifest.version.as_deref(), Some("2.0.0"));
    let contrib = contributions_for(&home, &config);
    assert!(contrib.instruction_text.contains("Updated instructions."));
    assert!(contrib.hooks.is_empty());
    assert_eq!(contrib.commands.len(), 2);

    // Uninstall removes record and managed copy.
    uninstall(&home, "demo-plugin").unwrap();
    assert!(!home.join("plugins/managed/demo-plugin").exists());
    assert!(InstalledState::load(&home).unwrap().plugins.is_empty());
    assert!(contributions_for(&home, &config).is_empty());
    assert!(uninstall(&home, "demo-plugin").is_err());
    assert_eq!(enabled_ids(&home, &config.plugins), Vec::<String>::new());
}

#[test]
fn broken_plugin_is_skipped_with_diagnostic() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let src = dir.path().join("src");
    fs::create_dir_all(&home).unwrap();
    write_fixture(&src, "demo-plugin");
    install_local(&home, &src, "0.1.0").unwrap();
    // Corrupt the managed manifest after install.
    fs::write(
        home.join("plugins/managed/demo-plugin/omnicode.plugin.json"),
        "{ not json",
    )
    .unwrap();
    let config = omnicode_config::Config::default();
    let contrib = contributions_for(&home, &config);
    assert!(contrib.manifests.is_empty());
    assert!(
        contrib
            .diagnostics
            .iter()
            .any(|d| d.contains("demo-plugin")),
        "{:?}",
        contrib.diagnostics
    );
}

#[test]
fn build_contributions_bounds_instruction_budget() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("big");
    fs::create_dir_all(&root).unwrap();
    // Three 30 KB entries are each under the 32 KB field cap but together
    // exceed the 64 KB per-prompt total budget.
    let block = "x".repeat(30 * 1024);
    fs::write(
        root.join("omnicode.plugin.json"),
        serde_json::json!({
            "name": "big",
            "instructions": [block.clone(), block.clone(), block]
        })
        .to_string(),
    )
    .unwrap();
    let validated = load_manifest(&root, "0.1.0").unwrap();
    let contrib = build_contributions(dir.path(), vec![validated], Vec::new());
    // The first plugin's 80 KB block exceeds the 64 KB total budget and is skipped.
    assert!(contrib.instruction_text.is_empty());
    assert!(
        contrib
            .diagnostics
            .iter()
            .any(|d| d.contains("65536") || d.contains("64 KB")),
        "{:?}",
        contrib.diagnostics
    );
}
