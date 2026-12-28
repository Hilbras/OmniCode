//! SDK plugin contribution wiring tests (spec 0024b): installed plugin
//! contributes skills, agents, MCP servers, hooks, commands and instructions;
//! disabling/uninstalling removes all of them.

use std::fs;

use omnicode_config::Config;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::plugins_runtime;
use omnicode_sdk::{Harness, instruction_delta};

fn write_fixture(root: &std::path::Path, name: &str) {
    fs::create_dir_all(root.join("skills/using-demo")).unwrap();
    fs::write(
        root.join("skills/using-demo/SKILL.md"),
        "---\nname: using-demo\ndescription: Demo workflow\n---\n\n# Demo skill body\n",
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
    fs::write(
        root.join("omnicode.plugin.json"),
        serde_json::json!({
            "name": name,
            "version": "1.0.0",
            "permissions": ["hooks", "commands", "mcpServers"],
            "skills": "./skills",
            "agents": "./agents",
            "commands": "./commands",
            "instructions": ["Plugin instruction marker."],
            "hooks": [{
                "event": "PreToolUse",
                "matcher": "Bash",
                "command": "true",
                "timeout": 5
            }],
            "mcpServers": {
                "demo": {"command": "true"}
            }
        })
        .to_string(),
    )
    .unwrap();
}

#[test]
fn enabled_plugin_contributes_everywhere_and_disable_removes_all() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    let src = dir.path().join("src-plugin");
    write_fixture(&src, "demo-plugin");
    omnicode_plugins::install_local(&home, &src, "0.1.0").unwrap();

    let config = Config::default();
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("plugins").unwrap();

    // Skills catalog includes the plugin skill (untrusted plugin source).
    let catalog = harness.skills_catalog(&work).unwrap();
    let skill = catalog
        .list()
        .iter()
        .find(|s| s.name == "using-demo")
        .expect("plugin skill visible");
    assert_eq!(skill.source, omnicode_sdk::skills::SkillSource::Plugin);

    // Agent discovery includes the plugin agent dir.
    let agent_dirs = plugins_runtime::agent_dirs(&home, &config);
    assert_eq!(agent_dirs.len(), 1);
    assert_eq!(agent_dirs[0].0, "demo-plugin");

    // Plugin hook runner includes the plugin hook rule.
    let runner = plugins_runtime::runner_for(
        &home,
        &config,
        omnicode_hooks::HookContext::new("s", "t", &work),
    )
    .expect("plugin hook runner");
    assert!(runner.has_hooks_for(omnicode_hooks::HookEvent::PreToolUse));

    // MCP servers are namespaced by plugin id.
    let servers = plugins_runtime::mcp_servers(&home, &config);
    assert!(servers.contains_key("demo-plugin__demo"));

    // Commands resolve and render.
    let cmd = plugins_runtime::find_command(&home, &config, "demo-plugin:report").unwrap();
    assert_eq!(cmd.render("TSLA"), "Report on TSLA.");

    // Instructions flow into the durable instruction baseline.
    let event = instruction_delta::sync_before_delivery(&handle, &config, &work, None)
        .unwrap()
        .expect("initial instructions event");
    assert!(event.payload["delta"].get("plugins").is_some());
    let events = handle.events().unwrap();
    let baseline = instruction_delta::baseline_values(&handle, &events)
        .unwrap()
        .expect("baseline values");
    let text = baseline.get("plugins").expect("plugins instruction value");
    assert!(text.contains("Plugin instruction marker."), "{text}");

    // Disable: every contribution disappears.
    omnicode_plugins::set_enabled(&home, "demo-plugin", false).unwrap();
    let catalog = harness.skills_catalog(&work).unwrap();
    assert!(catalog.list().iter().all(|s| s.name != "using-demo"));
    assert!(plugins_runtime::agent_dirs(&home, &config).is_empty());
    assert!(plugins_runtime::mcp_servers(&home, &config).is_empty());
    assert!(plugins_runtime::commands(&home, &config).is_empty());
    assert!(plugins_runtime::instruction_text(&home, &config).is_none());
    assert!(
        plugins_runtime::runner_for(
            &home,
            &config,
            omnicode_hooks::HookContext::new("s", "t", &work)
        )
        .is_none()
    );
}
