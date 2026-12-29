//! Case-aware path matching and `decide_call`/`preview_call` truth-table tests
//! (spec 0051a).

use std::collections::BTreeSet;

use omnicode_agent::{
    EvaluateOptions, Permission, Policy, PolicyEffect, PolicyRule, decide_call, ignores_case,
    preview_call,
};
use omnicode_tools::contract::ToolMeta;
use omnicode_tools::path_policy::PathPolicy;
use serde_json::json;

fn rule(effect: PolicyEffect, action: &str, resource: &str) -> PolicyRule {
    PolicyRule::new(effect, action, resource)
}

#[test]
fn path_case_matrix_windows_posix_sandboxes_and_machine_hook() {
    let opts = EvaluateOptions::new().with_case_insensitive(false);
    let rules = vec![
        rule(PolicyEffect::Allow, "*", "*"),
        rule(PolicyEffect::Deny, "read", "C:/Users/Alice/*"),
        rule(PolicyEffect::Deny, "read", "//server/share/*"),
        rule(PolicyEffect::Deny, "read", "win:C:/Windows/*"),
        rule(PolicyEffect::Deny, "read", "win://server/share/*"),
    ];
    let policy = Policy::from_rules(rules);
    let check = |resource: &str| policy.evaluate_with("read", resource, &opts).effect;

    // Local Windows paths ignore case on every host, forward or backslash.
    assert_eq!(check("c:/users/alice/secret.txt"), PolicyEffect::Deny);
    assert_eq!(check("C:\\USERS\\ALICE\\secret.txt"), PolicyEffect::Deny);
    assert_eq!(check("//SERVER/Share/x"), PolicyEffect::Deny);
    assert_eq!(check("\\\\SERVER\\Share\\x"), PolicyEffect::Deny);
    // Machine-prefixed Windows paths ignore case on every host.
    assert_eq!(check("win:c:/windows/win.ini"), PolicyEffect::Deny);
    assert_eq!(check("win:\\\\SERVER\\Share\\x"), PolicyEffect::Deny);
    assert_eq!(check("win://SERVER/Share/x"), PolicyEffect::Deny);

    // Unprefixed POSIX paths follow the explicit case setting.
    let unprefixed = Policy::from_rules(vec![rule(PolicyEffect::Deny, "read", "src/secret.ts")]);
    assert_eq!(
        unprefixed
            .evaluate_with("read", "src/SECRET.ts", &opts)
            .effect,
        PolicyEffect::Ask
    );
    let insensitive = EvaluateOptions::new().with_case_insensitive(true);
    assert_eq!(
        unprefixed
            .evaluate_with("read", "src/SECRET.ts", &insensitive)
            .effect,
        PolicyEffect::Deny
    );

    // POSIX workspace sandboxes stay case-sensitive on every host for all
    // path actions; Windows tails inside the sandbox still ignore case.
    for action in ["read", "edit", "external_directory"] {
        let sandbox = Policy::from_rules(vec![
            rule(PolicyEffect::Ask, "*", "*"),
            rule(PolicyEffect::Allow, action, "wrk_abc:/workspace/secret/*"),
        ]);
        assert_eq!(
            sandbox
                .evaluate_with(action, "wrk_abc:/workspace/secret/file", &opts)
                .effect,
            PolicyEffect::Allow
        );
        assert_eq!(
            sandbox
                .evaluate_with(action, "wrk_abc:/workspace/Secret/file", &opts)
                .effect,
            PolicyEffect::Ask
        );
    }
    let sandbox_win = Policy::from_rules(vec![rule(
        PolicyEffect::Deny,
        "read",
        "wrk_abc:C:/Windows/*",
    )]);
    assert_eq!(
        sandbox_win
            .evaluate_with("read", "wrk_abc:c:/windows/win.ini", &opts)
            .effect,
        PolicyEffect::Deny
    );
}

#[test]
fn machine_case_insensitivity_hook_overrides_platform_default() {
    let hook = |machine: &str| match machine {
        "mac" => Some(true),
        "box" => Some(false),
        _ => None,
    };
    let opts = EvaluateOptions::new()
        .with_case_insensitive(false)
        .with_machine_case(&hook);
    let policy = Policy::from_rules(vec![
        rule(PolicyEffect::Deny, "read", "mac:/Users/x/.ssh/*"),
        rule(PolicyEffect::Deny, "read", "box:/work/src/*"),
        rule(PolicyEffect::Allow, "read", "box:/work/src/public/*"),
        rule(PolicyEffect::Allow, "read", "mac:v2/public/*"),
    ]);
    let eval = |resource: &str| policy.evaluate_with("read", resource, &opts).effect;
    assert_eq!(eval("mac:/Users/x/.SSH/id_rsa"), PolicyEffect::Deny);
    assert_eq!(eval("box:/work/src/PUBLIC/secret.md"), PolicyEffect::Deny);
    // Non-path tail (`v2/...`) does not consult the machine hook; explicit
    // case_insensitive=false keeps the allow rule case-sensitive.
    assert_eq!(eval("mac:v2/PUBLIC/secret.ts"), PolicyEffect::Ask);

    assert!(ignores_case("read", Some("mac:*"), &opts));
    assert!(!ignores_case("read", Some("box:*"), &opts));
    assert!(!ignores_case("read", Some("unknown:/work/a"), &opts));
    // Non-path actions are not governed by path case options.
    assert_eq!(
        ignores_case("bash", Some("SRC/X"), &opts),
        cfg!(target_os = "windows")
    );
}

fn meta(name: &str) -> ToolMeta {
    let mut meta = ToolMeta::new(name, "d", json!({"type": "object"}));
    if name == "Bash" {
        meta.side_effect = omnicode_tools::SideEffect::All;
    }
    meta
}

#[test]
fn decide_call_truth_table_preserves_visible_behavior_with_algebra() {
    let path_policy = PathPolicy::new("/ws", "/home/u", &["**/.env".to_string()]);
    let approved = BTreeSet::new();
    let read = meta("Read");
    let write = meta("Write");
    let bash = meta("Bash");

    // manual: builtin read-only runs, everything else asks.
    assert_eq!(
        decide_call(
            "manual",
            &read,
            &json!({"path": "a"}),
            &[],
            &approved,
            &path_policy
        )
        .permission,
        Permission::Ask
    );
    let mut builtin_read = read.clone();
    builtin_read.read_only = true;
    assert_eq!(
        decide_call(
            "manual",
            &builtin_read,
            &json!({"path": "a"}),
            &[],
            &approved,
            &path_policy
        )
        .permission,
        Permission::Allow
    );
    assert_eq!(
        decide_call(
            "manual",
            &write,
            &json!({"path": "a"}),
            &[],
            &approved,
            &path_policy
        )
        .permission,
        Permission::Ask
    );

    // auto: routine write inside allowed; external/sensitive/outside ask.
    assert_eq!(
        decide_call(
            "auto",
            &write,
            &json!({"path": "src/a"}),
            &[],
            &approved,
            &path_policy
        )
        .permission,
        Permission::Allow
    );
    let outside = decide_call(
        "auto",
        &write,
        &json!({"path": "/tmp/x"}),
        &[omnicode_tools::ToolAccess::write("/tmp/x")],
        &approved,
        &path_policy,
    );
    assert_eq!(outside.permission, Permission::Ask);
    assert!(outside.reason.unwrap().contains("outside"));
    let sensitive = decide_call(
        "auto",
        &read,
        &json!({"path": "/home/u/x/id_rsa"}),
        &[omnicode_tools::ToolAccess::read("/home/u/x/id_rsa")],
        &approved,
        &path_policy,
    );
    assert_eq!(sensitive.permission, Permission::Ask);
    assert!(sensitive.reason.unwrap().contains("sensitive"));
    assert_eq!(
        decide_call(
            "auto",
            &bash,
            &json!({"command": "echo hi"}),
            &[omnicode_tools::ToolAccess::All],
            &approved,
            &path_policy
        )
        .permission,
        Permission::Ask
    );

    // yolo: sensitive/outside/all-access allow, hard-deny still denies.
    assert_eq!(
        decide_call(
            "yolo",
            &read,
            &json!({"path": "/home/u/x/id_rsa"}),
            &[omnicode_tools::ToolAccess::read("/home/u/x/id_rsa")],
            &approved,
            &path_policy,
        )
        .permission,
        Permission::Allow
    );
    assert_eq!(
        decide_call(
            "yolo",
            &write,
            &json!({"path": ".env"}),
            &[omnicode_tools::ToolAccess::write(".env")],
            &approved,
            &path_policy,
        )
        .permission,
        Permission::Deny
    );

    // Saved approval fallback settles Ask, never hard-denies.
    let bash_args = json!({"command": "printf one"});
    let mut approved = BTreeSet::new();
    approved.insert(omnicode_agent::action_fingerprint("Bash", &bash_args));
    let allowed = decide_call(
        "auto",
        &bash,
        &bash_args,
        &[omnicode_tools::ToolAccess::All],
        &approved,
        &path_policy,
    );
    assert_eq!(allowed.permission, Permission::Allow);
    assert_eq!(
        decide_call(
            "auto",
            &bash,
            &json!({"command": "printf two"}),
            &[omnicode_tools::ToolAccess::All],
            &approved,
            &path_policy,
        )
        .permission,
        Permission::Ask
    );
    let env_args = json!({"path": ".env"});
    let mut env_approved = BTreeSet::new();
    env_approved.insert(omnicode_agent::action_fingerprint("Write", &env_args));
    assert_eq!(
        decide_call(
            "auto",
            &write,
            &env_args,
            &[omnicode_tools::ToolAccess::write(".env")],
            &env_approved,
            &path_policy,
        )
        .permission,
        Permission::Deny
    );

    // preview_call is the same decision.
    assert_eq!(
        preview_call(
            "auto",
            &write,
            &json!({"path": "src/a"}),
            &[],
            &approved,
            &path_policy
        ),
        decide_call(
            "auto",
            &write,
            &json!({"path": "src/a"}),
            &[],
            &approved,
            &path_policy
        )
    );
}
