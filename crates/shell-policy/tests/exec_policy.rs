//! Exec-policy cases (old `execPolicy.test.ts` + `execPolicyRule.test.ts`).

use omnicode_shell_policy::{
    ExecDecision, ExecPolicy, MatchReason, empty_exec_policy,
    exec_policy_allowed_hosts_from_metadata, load_exec_policy, match_exec_policy,
    read_exec_policy_file, resolve_exec_policy_path,
};

fn policy(file: serde_json::Value) -> ExecPolicy {
    load_exec_policy(&file, "p").unwrap()
}

fn sample() -> ExecPolicy {
    policy(serde_json::json!({
        "version": 1,
        "rules": [
            {"decision": "allow", "prefix": "git status"},
            {"decision": "allow", "prefix": ["cargo", "test"]},
            {"decision": "forbidden", "prefix": "rm", "sticky": true},
            {"decision": "prompt", "alternatives": [["git", "push"]]},
            {"decision": "allow", "prefix": "curl", "hosts": ["API.Example.COM"]}
        ]
    }))
}

#[test]
fn rejects_malformed_files_with_a_path() {
    assert!(load_exec_policy(&serde_json::json!(null), "p").is_err());
    let err = load_exec_policy(&serde_json::json!({"version": 2, "rules": []}), "p").unwrap_err();
    assert!(err.message.contains("version must be 1"), "{err}");
    let err = load_exec_policy(&serde_json::json!({"version": 1, "rules": [{}]}), "p").unwrap_err();
    assert!(err.message.contains("decision must be one of"), "{err}");
    let err = load_exec_policy(
        &serde_json::json!({"version": 1, "rules": [{"decision": "allow"}]}),
        "p",
    )
    .unwrap_err();
    assert!(
        err.message.contains("rule needs prefix or alternatives"),
        "{err}"
    );
    let err = load_exec_policy(
        &serde_json::json!({"version": 1, "rules": [
            {"decision": "allow", "prefix": "git", "examples": [{"command": "ls", "matches": true}]}
        ]}),
        "p",
    )
    .unwrap_err();
    assert!(err.message.contains("does not match its rule"), "{err}");
    let err = load_exec_policy(
        &serde_json::json!({"version": 1, "rules": [
            {"decision": "allow", "prefix": "git", "examples": [{"command": "git status", "matches": false}]}
        ]}),
        "p",
    )
    .unwrap_err();
    assert!(
        err.message.contains("matches but is marked not-matching"),
        "{err}"
    );
}

#[test]
fn rejects_hosts_amendment_that_would_be_dropped() {
    for hosts in [
        serde_json::json!([]),
        serde_json::json!([""]),
        serde_json::json!(["   "]),
        serde_json::json!(["api.example.com", ""]),
        serde_json::json!([3]),
    ] {
        let err = load_exec_policy(
            &serde_json::json!({"version": 1, "rules": [{"decision": "allow", "prefix": "curl", "hosts": hosts}]}),
            "p",
        )
        .unwrap_err();
        assert!(
            err.message.contains("hosts must be a non-empty array"),
            "{err}"
        );
    }
    for decision in ["prompt", "prompt-user", "forbidden"] {
        let err = load_exec_policy(
            &serde_json::json!({"version": 1, "rules": [{"decision": decision, "prefix": "curl", "hosts": ["api.example.com"]}]}),
            "p",
        )
        .unwrap_err();
        assert!(
            err.message.contains("hosts requires an allow decision"),
            "{err}"
        );
    }
    assert!(
        load_exec_policy(
            &serde_json::json!({"version": 1, "rules": [{"decision": "allow", "prefix": "curl", "hosts": ["api.example.com"]}]}),
            "p",
        )
        .is_ok()
    );
}

#[test]
fn rejects_example_shadowed_by_more_specific_rule() {
    let ok = load_exec_policy(
        &serde_json::json!({"version": 1, "rules": [
            {"decision": "allow", "prefix": "git"},
            {"decision": "forbidden", "alternatives": [["git", "push"]]}
        ]}),
        "p",
    );
    assert!(ok.is_ok());
    let err = load_exec_policy(
        &serde_json::json!({"version": 1, "rules": [
            {"decision": "allow", "prefix": "git", "examples": [{"command": "git push origin main", "matches": true}]},
            {"decision": "forbidden", "alternatives": [["git", "push"]]}
        ]}),
        "p",
    )
    .unwrap_err();
    assert!(err.message.contains("shadowed by another rule"), "{err}");
}

#[test]
fn matches_prefixes_and_alternatives() {
    let p = sample();
    assert_eq!(
        match_exec_policy("git status --short", &p, false).decision,
        ExecDecision::Allow
    );
    assert_eq!(
        match_exec_policy("cargo test --all", &p, false).decision,
        ExecDecision::Allow
    );
    assert_eq!(
        match_exec_policy("git status --short", &p, false).reason,
        MatchReason::Rule
    );
}

#[test]
fn prefers_more_specific_alternative_over_broader_prefix() {
    let p = policy(serde_json::json!({"version": 1, "rules": [
        {"decision": "allow", "prefix": "git"},
        {"decision": "prompt", "alternatives": [["git", "push"]]}
    ]}));
    assert_eq!(
        match_exec_policy("git push origin main", &p, false).decision,
        ExecDecision::Prompt
    );
    assert_eq!(
        match_exec_policy("git fetch", &p, false).decision,
        ExecDecision::Allow
    );
}

#[test]
fn keeps_sticky_rule_when_specificity_ties() {
    let p = policy(serde_json::json!({"version": 1, "rules": [
        {"decision": "allow", "prefix": "rm"},
        {"decision": "forbidden", "prefix": "rm", "sticky": true}
    ]}));
    assert_eq!(
        match_exec_policy("rm -rf build", &p, false).decision,
        ExecDecision::Forbidden
    );
}

#[test]
fn treats_shell_metacharacters_and_unbalanced_quotes_as_opaque() {
    let p = sample();
    let m = match_exec_policy("git status && rm -rf /", &p, false);
    assert_eq!(m.decision, ExecDecision::Forbidden);
    assert_eq!(m.reason, MatchReason::Opaque);
    let prompt_opaque = ExecPolicy {
        rules: sample().rules,
        opaque: ExecDecision::Prompt,
    };
    assert_eq!(
        match_exec_policy("git status", &prompt_opaque, false).decision,
        ExecDecision::Allow
    );
    assert_eq!(
        match_exec_policy("echo \"unbalanced", &p, false).reason,
        MatchReason::Opaque
    );
}

#[test]
fn canonicalizes_case() {
    let p = policy(
        serde_json::json!({"version": 1, "rules": [{"decision": "allow", "prefix": "MAKE"}]}),
    );
    assert_eq!(
        match_exec_policy("make build", &p, false).decision,
        ExecDecision::Allow
    );
}

#[test]
fn defaults_to_prompt_user_when_nothing_matches() {
    let p = sample();
    let m = match_exec_policy("python script.py", &p, false);
    assert_eq!(m.decision, ExecDecision::PromptUser);
    assert_eq!(m.reason, MatchReason::Default);
    assert_eq!(
        match_exec_policy("anything", &empty_exec_policy(), false).decision,
        ExecDecision::PromptUser
    );
}

#[test]
fn carries_host_restrictions_on_the_matched_rule() {
    let p = sample();
    let m = match_exec_policy("curl https://api.example.com", &p, false);
    assert_eq!(m.decision, ExecDecision::Allow);
    assert_eq!(
        m.rule.as_ref().unwrap().hosts,
        vec!["api.example.com".to_string()]
    );
}

#[test]
fn does_not_match_a_different_executable_with_the_same_argument_shape() {
    let p =
        policy(serde_json::json!({"version": 1, "rules": [{"decision": "allow", "prefix": "ls"}]}));
    assert_eq!(
        match_exec_policy("lsfoo", &p, false).reason,
        MatchReason::Default
    );
    assert_eq!(
        match_exec_policy("ls -la", &p, false).decision,
        ExecDecision::Allow
    );
}

#[test]
fn allowed_hosts_metadata_reads_well_formed_only() {
    let meta = serde_json::json!({"execPolicyAllowedHosts": ["api.example.com"]});
    assert_eq!(
        exec_policy_allowed_hosts_from_metadata(&meta),
        Some(vec!["api.example.com".into()])
    );
    assert_eq!(
        exec_policy_allowed_hosts_from_metadata(&serde_json::json!(null)),
        None
    );
    assert_eq!(
        exec_policy_allowed_hosts_from_metadata(&serde_json::json!("execPolicyAllowedHosts")),
        None
    );
    assert_eq!(
        exec_policy_allowed_hosts_from_metadata(&serde_json::json!({"execPolicyAllowedHosts": []})),
        None
    );
    assert_eq!(
        exec_policy_allowed_hosts_from_metadata(
            &serde_json::json!({"execPolicyAllowedHosts": ["a", 3]})
        ),
        None
    );
    assert_eq!(
        exec_policy_allowed_hosts_from_metadata(&serde_json::json!({"other": ["a"]})),
        None
    );
}

#[test]
fn reads_policy_files_and_reports_load_errors() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("exec-policy.json");
    std::fs::write(
        &path,
        r#"{"version":1,"rules":[{"decision":"allow","prefix":"git status"}]}"#,
    )
    .unwrap();
    let loaded = read_exec_policy_file(&path).unwrap();
    assert_eq!(loaded.rules.len(), 1);
    let missing = read_exec_policy_file(&dir.path().join("nope.json")).unwrap_err();
    assert!(missing.message.contains("cannot be read"), "{missing}");
    std::fs::write(&path, "{not json").unwrap();
    let bad = read_exec_policy_file(&path).unwrap_err();
    assert!(bad.message.contains("is not valid JSON"), "{bad}");
}

#[test]
fn resolves_policy_paths_against_home_never_workspace() {
    let home = std::path::Path::new("/home/u/.omnicode");
    let os_home = std::path::Path::new("/home/u");
    assert_eq!(
        resolve_exec_policy_path("~", home, os_home),
        std::path::PathBuf::from("/home/u")
    );
    assert_eq!(
        resolve_exec_policy_path("~/pol.json", home, os_home),
        std::path::PathBuf::from("/home/u/pol.json")
    );
    assert_eq!(
        resolve_exec_policy_path("pol.json", home, os_home),
        std::path::PathBuf::from("/home/u/.omnicode/pol.json")
    );
    assert_eq!(
        resolve_exec_policy_path("/etc/pol.json", home, os_home),
        std::path::PathBuf::from("/etc/pol.json")
    );
}
