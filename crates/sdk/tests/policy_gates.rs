//! Policy statement gates (spec 0051b): config layer ordering, every action's
//! gate, provider/MCP/skill/plugin/websearch filters.

mod policy_support;

use omnicode_config::{Config, Layer, merge, parse_toml};
use omnicode_sdk::mcp_bridge::load_all_server_configs;
use omnicode_sdk::plugins_runtime;
use omnicode_sdk::policy_gate::{PolicyGate, policy};
use omnicode_tools::{SideEffect, ToolMeta};
use policy_support::{harness, write_config, write_skill};
use serde_json::json;

fn config_with_policy(statements: &str) -> Config {
    parse_toml(&format!("[policy]\nstatements = [{statements}]\n")).unwrap()
}

#[test]
fn gates_cover_every_action_with_last_match_order() {
    let config = config_with_policy(
        r#"
  { effect = "deny", action = "provider.use", resource = "*" },
  { effect = "allow", action = "provider.use", resource = "anthropic" },
  { effect = "deny", action = "integration.connect", resource = "*" },
  { effect = "allow", action = "integration.connect", resource = "acme" },
  { effect = "deny", action = "integration.use", resource = "*" },
  { effect = "allow", action = "integration.use", resource = "acme" },
  { effect = "allow", action = "integration.use", resource = "acme#org_1" },
  { effect = "deny", action = "mcp.use", resource = "github" },
  { effect = "deny", action = "skill.use", resource = "dangerous" },
  { effect = "allow", action = "skill.use", resource = "deploy" },
  { effect = "deny", action = "plugin.use", resource = "legacy-*" },
  { effect = "deny", action = "websearch.use", resource = "*" },
  { effect = "allow", action = "websearch.use", resource = "exa" },
  { effect = "deny", action = "tool.use", resource = "shell:sudo *" }
"#,
    );
    let converted = policy(&config);
    assert_eq!(converted.statements().len(), 14);

    let gate = PolicyGate::from_config(&config);
    // provider.use
    assert!(gate.provider_use("anthropic"));
    assert!(!gate.provider_use("openai"));
    // integration.connect
    assert!(gate.integration_connect("acme"));
    assert!(!gate.integration_connect("other"));
    // integration.use: bare id matches only account-less use; #account needs
    // its own pattern.
    assert!(gate.integration_use("acme", None));
    assert!(gate.integration_use("acme", Some("org_1")));
    assert!(!gate.integration_use("acme", Some("org_2")));
    assert!(!gate.integration_use("other", None));
    // mcp.use
    assert!(!gate.mcp_use("github"));
    assert!(gate.mcp_use("docs"));
    // skill.use
    assert!(!gate.skill_use("dangerous"));
    assert!(gate.skill_use("deploy"));
    // plugin.use
    assert!(!gate.plugin_use("legacy-tools"));
    assert!(gate.plugin_use("modern"));
    // websearch.use
    assert!(gate.websearch_use("exa"));
    assert!(!gate.websearch_use("other"));
    // tool.use
    let mut bash = ToolMeta::new("Bash", "d", json!({"type": "object"}));
    bash.side_effect = SideEffect::All;
    assert!(
        gate.tool_use_denied(
            &bash,
            &json!({"command": "sudo rm -rf /"}),
            &[omnicode_tools::ToolAccess::All]
        )
        .is_some()
    );
    assert!(
        gate.tool_use_denied(
            &bash,
            &json!({"command": "echo hi"}),
            &[omnicode_tools::ToolAccess::All]
        )
        .is_none()
    );
}

#[test]
fn merged_policy_layers_last_match_managed_then_org_then_user_then_repo() {
    let project = parse_toml(
        "[policy]\nstatements = [{ effect = \"deny\", action = \"provider.use\", resource = \"local\" }]\n",
    )
    .unwrap();
    let global = parse_toml(
        "[policy]\nstatements = [{ effect = \"allow\", action = \"provider.use\", resource = \"local\" }]\n",
    )
    .unwrap();
    let org = parse_toml(
        "[policy]\nstatements = [{ effect = \"deny\", action = \"provider.use\", resource = \"local\" }]\n",
    )
    .unwrap();
    let managed = parse_toml(
        "[policy]\nstatements = [{ effect = \"allow\", action = \"provider.use\", resource = \"local\" }]\n",
    )
    .unwrap();

    // User/global overrides repo/project.
    let user_wins = merge(&[
        (Layer::Project, project.clone()),
        (Layer::Global, global.clone()),
    ]);
    assert!(PolicyGate::from_config(&user_wins).provider_use("local"));
    // Org overrides user/project.
    let org_wins = merge(&[
        (Layer::Project, project.clone()),
        (Layer::Global, global.clone()),
        (Layer::Org, org.clone()),
    ]);
    assert!(!PolicyGate::from_config(&org_wins).provider_use("local"));
    // Managed overrides org and everything below.
    let managed_wins = merge(&[
        (Layer::Project, project),
        (Layer::Global, global),
        (Layer::Org, org),
        (Layer::Managed, managed),
    ]);
    assert!(PolicyGate::from_config(&managed_wins).provider_use("local"));
}

#[test]
fn provider_use_gate_blocks_runtime_for_native_and_legacy_policies() {
    for policy_toml in [
        "[policy]\nstatements = [{ effect = \"deny\", action = \"provider.use\", resource = \"local\" }]\n",
        "disabled_providers = [\"local\"]\n",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let work = dir.path().join("work");
        let home = dir.path().join("home");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&home).unwrap();
        write_config(&home, "http://127.0.0.1:1", "yolo", policy_toml);
        let harness = harness(&home, &work);
        let handle = harness.create_session("denied provider").unwrap();
        let err = handle.prompt("hi").unwrap_err();
        assert_eq!(err.category, omnicode_sdk::ErrorCategory::Config);
        assert!(
            err.message
                .contains("provider 'local' is denied by configuration policy"),
            "{}",
            err.message
        );
    }
}

#[test]
fn mcp_use_gate_filters_servers_before_connect() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let servers = json!({
        "mcpServers": {
            "fake": {"command": "true"},
            "docs": {"command": "true"}
        }
    });
    std::fs::write(home.join("mcp.json"), servers.to_string()).unwrap();

    let all = load_all_server_configs(&home, &Config::default());
    assert!(all.contains_key("fake") && all.contains_key("docs"));

    let filtered = load_all_server_configs(
        &home,
        &config_with_policy(r#"{ effect = "deny", action = "mcp.use", resource = "fake" }"#),
    );
    assert!(!filtered.contains_key("fake"), "{:?}", filtered.keys());
    assert!(filtered.contains_key("docs"));
}

#[test]
fn plugin_use_gate_removes_every_contribution() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    let src = dir.path().join("src-plugin");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(src.join("skills/plugin-skill")).unwrap();
    std::fs::write(
        src.join("skills/plugin-skill/SKILL.md"),
        "---\nname: plugin-skill\ndescription: Plugin skill\n---\n\nBody\n",
    )
    .unwrap();
    std::fs::create_dir_all(src.join("commands")).unwrap();
    std::fs::write(
        src.join("commands/report.md"),
        "---\ndescription: Report\n---\n\nReport $ARGUMENTS.\n",
    )
    .unwrap();
    std::fs::write(
        src.join("omnicode.plugin.json"),
        json!({
            "name": "demo-plugin",
            "version": "1.0.0",
            "permissions": ["commands"],
            "skills": "./skills",
            "commands": "./commands",
            "instructions": ["Plugin marker."]
        })
        .to_string(),
    )
    .unwrap();
    omnicode_sdk::plugins::install_local(&home, &src, "0.1.0").unwrap();

    let allowed = Config::default();
    let contrib = plugins_runtime::contributions(&home, &allowed);
    assert_eq!(contrib.manifests.len(), 1);
    assert_eq!(contrib.skill_dirs.len(), 1);
    assert_eq!(contrib.commands.len(), 1);
    assert!(contrib.instruction_text.contains("Plugin marker."));

    let denied = config_with_policy(
        r#"{ effect = "deny", action = "plugin.use", resource = "demo-plugin" }"#,
    );
    assert!(plugins_runtime::contributions(&home, &denied).is_empty());
    assert!(plugins_runtime::plugin_skill_roots(&home, &denied).is_empty());
    assert!(plugins_runtime::commands(&home, &denied).is_empty());
    assert!(plugins_runtime::instruction_text(&home, &denied).is_none());
    assert!(plugins_runtime::mcp_servers(&home, &denied).is_empty());
}

#[test]
fn skill_use_gate_filters_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
    let skills = work.join(".omnicode/skills");
    write_skill(&skills, "keepskill", "Keep this one");
    write_skill(&skills, "dropskill", "Drop this one");
    write_config(
        &home,
        "http://127.0.0.1:1",
        "yolo",
        "[policy]\nstatements = [{ effect = \"deny\", action = \"skill.use\", resource = \"dropskill\" }]\n",
    );
    let harness = harness(&home, &work);
    let catalog = harness.skills_catalog(&work).unwrap();
    let names: Vec<&str> = catalog.list().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["keepskill"]);
}
