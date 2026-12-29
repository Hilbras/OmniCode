//! Policy statement evaluator + `tool.use` mapping/gate tests (spec 0051b).

use omnicode_agent::{
    ACTION_MCP_USE, ACTION_PLUGIN_USE, ACTION_PROVIDER_USE, ACTION_SKILL_USE, ACTION_TOOL_USE,
    ACTION_WEBSEARCH_USE, EvaluateOptions, PolicyStatement, StatementEffect, StatementPolicy,
    integration_resource, tool_use_request,
};
use omnicode_tools::contract::ToolAccess;
use omnicode_tools::{SideEffect, ToolMeta};
use serde_json::json;

fn deny(action: &str, resource: &str) -> PolicyStatement {
    PolicyStatement::deny(action, resource)
}

fn allow(action: &str, resource: &str) -> PolicyStatement {
    PolicyStatement::allow(action, resource)
}

fn meta(name: &str) -> ToolMeta {
    let mut meta = ToolMeta::new(name, "d", json!({"type": "object"}));
    if name == "Bash" {
        meta.side_effect = SideEffect::All;
    }
    meta
}

#[test]
fn last_match_wins_with_wildcards_and_default_allow() {
    let policy = StatementPolicy::new(vec![
        deny(ACTION_PROVIDER_USE, "*"),
        allow(ACTION_PROVIDER_USE, "anthropic"),
        allow(ACTION_PROVIDER_USE, "company-*"),
        deny(ACTION_PROVIDER_USE, "company-secret"),
        deny(ACTION_MCP_USE, "git?ub"),
        allow(ACTION_SKILL_USE, "deploy"),
        deny(ACTION_PLUGIN_USE, "legacy-*"),
        allow(ACTION_WEBSEARCH_USE, "exa"),
        deny(ACTION_WEBSEARCH_USE, "*.evil"),
    ]);
    assert!(policy.denies(ACTION_PROVIDER_USE, "openai"));
    assert!(policy.allows(ACTION_PROVIDER_USE, "anthropic"));
    assert!(policy.allows(ACTION_PROVIDER_USE, "company-internal"));
    assert!(policy.denies(ACTION_PROVIDER_USE, "company-secret"));
    assert!(policy.denies(ACTION_MCP_USE, "github"));
    assert!(policy.allows(ACTION_MCP_USE, "gitlab"));
    assert!(policy.allows(ACTION_SKILL_USE, "deploy"));
    assert!(policy.denies(ACTION_PLUGIN_USE, "legacy-tools"));
    assert!(policy.allows(ACTION_WEBSEARCH_USE, "exa"));
    assert!(policy.denies(ACTION_WEBSEARCH_USE, "search.evil"));

    // Empty policy allows everything (gate semantics, not permission grant).
    let empty = StatementPolicy::empty();
    assert!(empty.is_empty());
    assert!(empty.allows(ACTION_PROVIDER_USE, "anything"));
}

#[test]
fn tool_use_request_maps_tools_and_resources() {
    let bash = tool_use_request(
        &meta("Bash"),
        &json!({"command": "git status"}),
        &[ToolAccess::All],
    );
    assert_eq!(bash.action, "shell");
    assert_eq!(bash.resources, vec!["git status"]);

    let read = tool_use_request(
        &meta("Read"),
        &json!({"path": "src/lib.rs"}),
        &[ToolAccess::read("src/lib.rs")],
    );
    assert_eq!(
        (read.action.as_str(), read.resources.clone()),
        ("read", vec!["src/lib.rs".to_string()])
    );

    let write = tool_use_request(
        &meta("Write"),
        &json!({"path": "notes.md"}),
        &[ToolAccess::write("notes.md")],
    );
    assert_eq!(write.action, "edit");
    assert_eq!(write.resources, vec!["notes.md"]);

    let patch = tool_use_request(
        &meta("ApplyPatch"),
        &json!({"patch": "..."}),
        &[ToolAccess::write("a.rs"), ToolAccess::write("b.rs")],
    );
    assert_eq!(patch.action, "edit");
    assert_eq!(patch.resources, vec!["a.rs", "b.rs"]);

    let notebook_read = tool_use_request(
        &meta("NotebookEdit"),
        &json!({"action": "read", "path": "n.ipynb"}),
        &[ToolAccess::read("n.ipynb")],
    );
    assert_eq!(notebook_read.action, "read");
    let notebook_edit = tool_use_request(
        &meta("NotebookEdit"),
        &json!({"action": "replace", "path": "n.ipynb"}),
        &[ToolAccess::write("n.ipynb")],
    );
    assert_eq!(notebook_edit.action, "edit");

    let grep = tool_use_request(
        &meta("Grep"),
        &json!({"pattern": "TODO", "path": "src"}),
        &[ToolAccess::File {
            op: omnicode_tools::contract::FileOp::Search,
            path: "src".into(),
            recursive: true,
        }],
    );
    assert_eq!(
        (grep.action.as_str(), grep.resources.clone()),
        ("grep", vec!["TODO".to_string()])
    );
    let glob = tool_use_request(&meta("Glob"), &json!({"pattern": "**/*.rs"}), &[]);
    assert_eq!(
        (glob.action.as_str(), glob.resources.clone()),
        ("glob", vec!["**/*.rs".to_string()])
    );

    let skill = tool_use_request(&meta("Skill"), &json!({"name": "deploy"}), &[]);
    assert_eq!(
        (skill.action.as_str(), skill.resources.clone()),
        ("skill", vec!["deploy".to_string()])
    );
    let search = tool_use_request(&meta("WebSearch"), &json!({"query": "rust"}), &[]);
    assert_eq!(
        (search.action.as_str(), search.resources.clone()),
        ("websearch", vec!["rust".to_string()])
    );
    let generic = tool_use_request(&meta("Agent"), &json!({"prompt": "x"}), &[]);
    assert_eq!(
        (generic.action.as_str(), generic.resources.clone()),
        ("agent", vec!["*".to_string()])
    );

    // Missing inputs fall back to `*` so broad rules still match.
    let missing_bash = tool_use_request(&meta("Bash"), &json!({}), &[]);
    assert_eq!(missing_bash.resources, vec!["*"]);
    let patch_all = tool_use_request(&meta("ApplyPatch"), &json!({}), &[ToolAccess::All]);
    assert_eq!(patch_all.resources, vec!["*"]);
}

#[test]
fn tool_use_gate_is_allow_only_for_deny_but_never_grants_permission() {
    let policy = StatementPolicy::new(vec![
        deny(ACTION_TOOL_USE, "shell:*"),
        allow(ACTION_TOOL_USE, "shell:git *"),
        deny(ACTION_TOOL_USE, "shell:git push *"),
        deny(ACTION_TOOL_USE, "read:*.env"),
        allow(ACTION_TOOL_USE, "read:src/*"),
        deny(ACTION_TOOL_USE, "edit:*.env"),
    ]);
    let bash = meta("Bash");
    assert!(
        policy
            .tool_use_denied(&bash, &json!({"command": "ls"}), &[ToolAccess::All])
            .is_some()
    );
    assert!(
        policy
            .tool_use_denied(&bash, &json!({"command": "git status"}), &[ToolAccess::All])
            .is_none()
    );
    assert!(
        policy
            .tool_use_denied(
                &bash,
                &json!({"command": "git push origin main"}),
                &[ToolAccess::All]
            )
            .is_some()
    );

    let read = meta("Read");
    assert!(
        policy
            .tool_use_denied(
                &read,
                &json!({"path": "secrets/.env"}),
                &[ToolAccess::read("secrets/.env")]
            )
            .is_some()
    );
    assert!(
        policy
            .tool_use_denied(
                &read,
                &json!({"path": "src/lib.rs"}),
                &[ToolAccess::read("src/lib.rs")]
            )
            .is_none()
    );

    // A lone allow statement only means "not denied"; the permission layer
    // still decides ask/allow (there is no permission result in this API).
    let allow_only = StatementPolicy::new(vec![allow(ACTION_TOOL_USE, "*")]);
    assert!(allow_only.allows(ACTION_TOOL_USE, "shell:rm -rf /"));
    assert!(
        allow_only
            .tool_use_denied(&bash, &json!({"command": "rm -rf /"}), &[ToolAccess::All])
            .is_none()
    );

    // Multiple resources: a denied target refuses the whole call.
    let patch = meta("ApplyPatch");
    assert!(
        policy
            .tool_use_denied(
                &patch,
                &json!({}),
                &[
                    ToolAccess::write("src/lib.rs"),
                    ToolAccess::write("secrets/.env")
                ]
            )
            .is_some()
    );
}

#[test]
fn tool_use_case_follows_permission_action_and_resource() {
    let opts = EvaluateOptions::new().with_case_insensitive(false);
    let policy = StatementPolicy::new(vec![
        deny(ACTION_TOOL_USE, "read:win:C:/Secrets/*"),
        deny(ACTION_TOOL_USE, "read:src/*"),
        allow(ACTION_TOOL_USE, "read:src/public/*"),
        deny(ACTION_TOOL_USE, "shell:GIT PUSH *"),
    ]);
    assert_eq!(
        policy.tool_decision_with("read", "win:c:/secrets/token.txt", &opts),
        StatementEffect::Deny
    );
    assert_eq!(
        policy.tool_decision_with("read", "src/PUBLIC/readme.md", &opts),
        StatementEffect::Deny
    );
    // Shell commands keep case outside Windows.
    assert_eq!(
        policy.tool_decision_with("shell", "git push origin main", &opts),
        if cfg!(target_os = "windows") {
            StatementEffect::Deny
        } else {
            StatementEffect::Allow
        }
    );
}

#[test]
fn integration_resource_uses_hash_account_only_when_present() {
    assert_eq!(integration_resource("acme", None), "acme");
    assert_eq!(integration_resource("acme", Some("")), "acme");
    assert_eq!(integration_resource("acme", Some("org_1")), "acme#org_1");
    assert_eq!(
        integration_resource("https://ai.acme.com", Some("acc")),
        "https://ai.acme.com#acc"
    );
}
