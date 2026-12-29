//! Policy statement config tests (spec 0051b): parsing, legacy provider-list
//! migration, and layer ordering repo < user < org < managed.

use omnicode_config::{
    Layer, PolicyAction, PolicyEffect, PolicyStatement, merge, parse_toml, read_file, write_file,
};

fn statement(effect: PolicyEffect, action: PolicyAction, resource: &str) -> PolicyStatement {
    PolicyStatement::new(effect, action, resource)
}

#[test]
fn policy_section_parses_all_actions_and_rejects_invalid() {
    let config = parse_toml(
        r#"
[policy]
statements = [
  { effect = "deny", action = "provider.use", resource = "bad-*" },
  { effect = "allow", action = "tool.use", resource = "shell:git *" },
  { effect = "deny", action = "integration.connect", resource = "*" },
  { effect = "allow", action = "integration.use", resource = "acme#org_1" },
  { effect = "deny", action = "mcp.use", resource = "github" },
  { effect = "allow", action = "skill.use", resource = "deploy" },
  { effect = "deny", action = "plugin.use", resource = "legacy-*" },
  { effect = "allow", action = "websearch.use", resource = "exa" },
]
"#,
    )
    .unwrap();
    assert_eq!(config.policy.statements.len(), 8);
    assert_eq!(
        config
            .policy
            .statements
            .iter()
            .map(|statement| statement.action.as_str())
            .collect::<Vec<_>>(),
        vec![
            "provider.use",
            "tool.use",
            "integration.connect",
            "integration.use",
            "mcp.use",
            "skill.use",
            "plugin.use",
            "websearch.use",
        ]
    );
    assert_eq!(config.policy.statements[0].effect, PolicyEffect::Deny);
    assert_eq!(config.policy.statements[0].resource, "bad-*");

    // Unknown action, effect, field and stray section fields fail parsing.
    assert!(
        parse_toml(
            "[policy]\nstatements = [{ effect = \"deny\", action = \"future.action\", resource = \"*\" }]\n"
        )
        .is_err()
    );
    assert!(
        parse_toml(
            "[policy]\nstatements = [{ effect = \"ask\", action = \"provider.use\", resource = \"*\" }]\n"
        )
        .is_err()
    );
    assert!(
        parse_toml(
            "[policy]\nstatements = [{ effect = \"deny\", action = \"provider.use\", resource = \"*\", extra = 1 }]\n"
        )
        .is_err()
    );
    assert!(parse_toml("[policy]\nbogus = []\n").is_err());
}

#[test]
fn legacy_provider_lists_migrate_ahead_of_native_statements() {
    let config = parse_toml(
        r#"
enabled_providers = ["anthropic", "openai"]
disabled_providers = ["groq"]

[policy]
statements = [
  { effect = "allow", action = "provider.use", resource = "groq" },
]
"#,
    )
    .unwrap();
    assert!(config.enabled_providers.is_none());
    assert!(config.disabled_providers.is_none());
    assert_eq!(
        config.policy.statements,
        vec![
            statement(PolicyEffect::Deny, PolicyAction::ProviderUse, "*"),
            statement(PolicyEffect::Allow, PolicyAction::ProviderUse, "anthropic"),
            statement(PolicyEffect::Allow, PolicyAction::ProviderUse, "openai"),
            statement(PolicyEffect::Deny, PolicyAction::ProviderUse, "groq"),
            statement(PolicyEffect::Allow, PolicyAction::ProviderUse, "groq"),
        ]
    );

    // Empty allow-list denies every provider (deny * with no allow).
    let deny_all = parse_toml("enabled_providers = []\n").unwrap();
    assert_eq!(
        deny_all.policy.statements,
        vec![statement(
            PolicyEffect::Deny,
            PolicyAction::ProviderUse,
            "*"
        )]
    );
    // Disabled-only list produces just denies.
    let disabled = parse_toml("disabled_providers = [\"openai\"]\n").unwrap();
    assert_eq!(
        disabled.policy.statements,
        vec![statement(
            PolicyEffect::Deny,
            PolicyAction::ProviderUse,
            "openai"
        )]
    );

    // Rewriting emits native statements only and round-trips.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    write_file(&path, &config).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(!text.contains("enabled_providers"), "{text}");
    assert!(!text.contains("disabled_providers"), "{text}");
    assert_eq!(read_file(&path).unwrap().unwrap(), config);
}

#[test]
fn merge_orders_policy_repo_then_user_then_org_then_managed() {
    let project = parse_toml(
        "[policy]\nstatements = [{ effect = \"deny\", action = \"provider.use\", resource = \"local\" }, { effect = \"deny\", action = \"tool.use\", resource = \"shell:rm *\" }]\n",
    )
    .unwrap();
    let global = parse_toml(
        "[policy]\nstatements = [{ effect = \"allow\", action = \"provider.use\", resource = \"local\" }, { effect = \"allow\", action = \"tool.use\", resource = \"shell:*\" }]\n",
    )
    .unwrap();
    let org = parse_toml(
        "[policy]\nstatements = [{ effect = \"deny\", action = \"provider.use\", resource = \"bad-*\" }, { effect = \"deny\", action = \"provider.use\", resource = \"local\" }]\n",
    )
    .unwrap();
    let managed = parse_toml(
        "[policy]\nstatements = [{ effect = \"allow\", action = \"provider.use\", resource = \"local\" }]\n",
    )
    .unwrap();

    // Pass layers out of order: policy precedence is determined by layer, not
    // by the caller's array order. User/global overrides repo/project; org and
    // managed override both.
    let merged = merge(&[
        (Layer::Project, project),
        (Layer::Managed, managed),
        (Layer::Global, global),
        (Layer::Org, org),
    ]);
    assert_eq!(
        merged.policy.statements,
        vec![
            statement(PolicyEffect::Deny, PolicyAction::ProviderUse, "local"),
            statement(PolicyEffect::Deny, PolicyAction::ToolUse, "shell:rm *"),
            statement(PolicyEffect::Allow, PolicyAction::ProviderUse, "local"),
            statement(PolicyEffect::Allow, PolicyAction::ToolUse, "shell:*"),
            statement(PolicyEffect::Deny, PolicyAction::ProviderUse, "bad-*"),
            statement(PolicyEffect::Deny, PolicyAction::ProviderUse, "local"),
            statement(PolicyEffect::Allow, PolicyAction::ProviderUse, "local"),
        ]
    );

    // Org contributes policy statements only (not ordinary settings).
    let org_model = parse_toml(
        "[model]\nprovider = \"org-model\"\n[policy]\nstatements = [{ effect = \"deny\", action = \"mcp.use\", resource = \"*\" }]\n",
    )
    .unwrap();
    let merged_org = merge(&[
        (
            Layer::Global,
            parse_toml("[model]\nprovider = \"user\"\n").unwrap(),
        ),
        (Layer::Org, org_model),
    ]);
    assert_eq!(merged_org.model.provider, "user");
    assert_eq!(merged_org.policy.statements.len(), 1);
}

#[test]
fn merge_includes_legacy_lists_per_layer_and_preserves_document_order() {
    let project = parse_toml("disabled_providers = [\"openai\"]\n").unwrap();
    let global = parse_toml(
        "[policy]\nstatements = [{ effect = \"allow\", action = \"provider.use\", resource = \"openai\" }, { effect = \"deny\", action = \"provider.use\", resource = \"*\" }]\n",
    )
    .unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Project, project)]);
    assert_eq!(
        merged.policy.statements,
        vec![
            statement(PolicyEffect::Deny, PolicyAction::ProviderUse, "openai"),
            statement(PolicyEffect::Allow, PolicyAction::ProviderUse, "openai"),
            statement(PolicyEffect::Deny, PolicyAction::ProviderUse, "*"),
        ]
    );
}
