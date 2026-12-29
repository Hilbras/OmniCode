//! Permission policy algebra truth-table tests (spec 0051a): rules, override
//! layers, ask-only fallback, explicit-only actions, wildcards and case-aware
//! path matching.

use omnicode_agent::{Policy, PolicyEffect, PolicyRule, evaluate, evaluate_all, wildcard_match};

fn rule(effect: PolicyEffect, action: &str, resource: &str) -> PolicyRule {
    PolicyRule::new(effect, action, resource)
}

#[test]
fn rules_are_last_match_wins_with_wildcards_and_ask_default() {
    let policy = Policy::from_rules(vec![
        rule(PolicyEffect::Allow, "*", "*"),
        rule(PolicyEffect::Deny, "read", ".env"),
        rule(PolicyEffect::Ask, "read", "src/*"),
    ]);
    assert_eq!(evaluate(&policy, "read", ".env").effect, PolicyEffect::Deny);
    assert_eq!(
        evaluate(&policy, "read", "src/index.ts").effect,
        PolicyEffect::Ask
    );
    assert_eq!(
        evaluate(&policy, "read", "README.md").effect,
        PolicyEffect::Allow
    );
    assert_eq!(
        evaluate(&policy, "write", "src/x.rs").effect,
        PolicyEffect::Allow
    );
    // No match falls back to ask with resource "*".
    let empty = Policy::from_rules(vec![rule(PolicyEffect::Deny, "edit", "*.lock")]);
    let default = evaluate(&empty, "read", "anything");
    assert_eq!(default.effect, PolicyEffect::Ask);
    assert_eq!(default.action, "read");
    assert_eq!(default.resource, "*");

    // `?` matches one character; backslashes normalize to '/'.
    assert!(wildcard_match("src/a.ts", "src/?.ts", false));
    assert!(!wildcard_match("src/ab.ts", "src/?.ts", false));
    assert!(wildcard_match(
        "C:\\Users\\Alice\\x",
        "c:/users/alice/*",
        true
    ));
    assert!(!wildcard_match("src/index.ts", "src/*.rs", false));
}

#[test]
fn override_layers_are_last_match_wins_defaults_agent_session() {
    let defaults = Policy::from_rules(vec![rule(PolicyEffect::Ask, "*", "*")]);
    let agent = defaults
        .clone()
        .override_with(vec![rule(PolicyEffect::Allow, "read", "*")]);
    assert_eq!(
        evaluate(&agent, "read", "src/lib.rs").effect,
        PolicyEffect::Allow
    );
    assert_eq!(
        evaluate(&agent, "write", "src/lib.rs").effect,
        PolicyEffect::Ask
    );

    let session = agent
        .clone()
        .override_with(vec![rule(PolicyEffect::Deny, "read", "secrets/*")]);
    assert_eq!(
        evaluate(&session, "read", "secrets/key").effect,
        PolicyEffect::Deny
    );
    assert_eq!(
        evaluate(&session, "read", "src/lib.rs").effect,
        PolicyEffect::Allow
    );

    let flattened = Policy::override_policy(
        Policy::from_rules(vec![rule(PolicyEffect::Allow, "*", "*")]),
        Policy::from_rules(vec![rule(PolicyEffect::Deny, "write", "*")]),
    );
    assert!(matches!(flattened, Policy::Rules(rules) if rules.len() == 2));
    // Empty layers are identity elements.
    assert_eq!(
        Policy::empty().override_with(vec![rule(PolicyEffect::Deny, "*", "*")]),
        Policy::from_rules(vec![rule(PolicyEffect::Deny, "*", "*")])
    );
    assert_eq!(
        Policy::from_rules(vec![rule(PolicyEffect::Allow, "*", "*")]).override_with(vec![]),
        Policy::from_rules(vec![rule(PolicyEffect::Allow, "*", "*")])
    );
}

#[test]
fn fallback_settles_only_ask_and_preserves_deny_and_allow() {
    let ask_all = Policy::from_rules(vec![rule(PolicyEffect::Ask, "read", "*")]);
    let saved_allow = Policy::from_rules(vec![rule(PolicyEffect::Allow, "read", "src/*")]);
    let policy = Policy::fallback(ask_all.clone(), saved_allow.clone());
    assert_eq!(
        evaluate(&policy, "read", "src/lib.rs").effect,
        PolicyEffect::Allow
    );
    assert_eq!(
        evaluate(&policy, "read", "outside.txt").effect,
        PolicyEffect::Ask
    );

    // Deny from base is never settled by secondary allow.
    let base_deny = Policy::from_rules(vec![rule(PolicyEffect::Deny, "read", ".env")]);
    let allow_all = Policy::from_rules(vec![rule(PolicyEffect::Allow, "*", "*")]);
    let deny_policy = Policy::fallback(base_deny, allow_all.clone());
    assert_eq!(
        evaluate(&deny_policy, "read", ".env").effect,
        PolicyEffect::Deny
    );
    // A base deny on a specific resource does not block fallback for other
    // resources; an unmatched base also settles through the secondary.
    assert_eq!(
        evaluate(&deny_policy, "read", "README.md").effect,
        PolicyEffect::Allow
    );

    // Allow from base is never overridden by secondary deny.
    let base_allow = Policy::from_rules(vec![rule(PolicyEffect::Allow, "read", "public/*")]);
    let deny_all = Policy::from_rules(vec![rule(PolicyEffect::Deny, "*", "*")]);
    let allow_policy = Policy::fallback(base_allow, deny_all.clone());
    assert_eq!(
        evaluate(&allow_policy, "read", "public/x").effect,
        PolicyEffect::Allow
    );
    assert_eq!(
        evaluate(&allow_policy, "read", "private/x").effect,
        PolicyEffect::Deny
    );

    // Fallback of empty policies collapses to the non-empty side.
    assert_eq!(
        Policy::fallback(Policy::empty(), deny_all.clone()),
        deny_all
    );
    assert_eq!(Policy::fallback(ask_all.clone(), Policy::empty()), ask_all);
}

#[test]
fn explicit_actions_need_an_allow_rule_naming_them() {
    let all = rule(PolicyEffect::Allow, "*", "*");
    let named = rule(PolicyEffect::Allow, "artifact_publish", "console:*");
    let publish = |rules: Vec<PolicyRule>| {
        evaluate(
            &Policy::from_rules(rules),
            "artifact_publish",
            "console:org_1:private",
        )
        .effect
    };
    assert_eq!(publish(vec![all.clone()]), PolicyEffect::Ask);
    assert_eq!(
        publish(vec![all.clone(), named.clone()]),
        PolicyEffect::Allow
    );
    assert_eq!(
        publish(vec![named.clone(), rule(PolicyEffect::Deny, "*", "*")]),
        PolicyEffect::Deny
    );
    assert_eq!(
        publish(vec![
            named.clone(),
            rule(PolicyEffect::Ask, "artifact_*", "*")
        ]),
        PolicyEffect::Ask
    );
    assert_eq!(
        publish(vec![rule(PolicyEffect::Allow, "artifact_*", "*")]),
        PolicyEffect::Ask
    );
    assert_eq!(
        evaluate(&Policy::from_rules(vec![all]), "read", "console:x").effect,
        PolicyEffect::Allow
    );
}

#[test]
fn evaluate_all_uses_deny_then_ask_then_allow_lattice() {
    let policy = Policy::from_rules(vec![
        rule(PolicyEffect::Allow, "read", "*"),
        rule(PolicyEffect::Ask, "read", "src/*"),
        rule(PolicyEffect::Deny, "read", ".env"),
    ]);
    let list = |items: &[&str]| items.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert_eq!(
        evaluate_all(&policy, "read", &list(&["README.md"])),
        PolicyEffect::Allow
    );
    assert_eq!(
        evaluate_all(&policy, "read", &list(&["README.md", "src/lib.rs"])),
        PolicyEffect::Ask
    );
    assert_eq!(
        evaluate_all(&policy, "read", &list(&["README.md", "src/lib.rs", ".env"])),
        PolicyEffect::Deny
    );
}
