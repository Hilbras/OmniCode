//! `[budgets]` config section parse/merge tests (spec 0023e).

use omnicode_config::{Config, Layer, merge};

#[test]
fn budgets_section_parses_and_resolves() {
    let config: Config = toml::from_str(
        r#"
[budgets.session]
max_tokens = 50000
max_turns = 10
max_wall_clock_seconds = 3600

[budgets.agent]
max_tokens = 5000
max_turns = 2
max_wall_clock_seconds = 60

[budgets.pricing]
input_per_mtok = 3.0
output_per_mtok = 15.0
cache_read_per_mtok = 0.3
cache_write_per_mtok = 3.75
"#,
    )
    .unwrap();
    assert!(!config.budgets.is_empty());
    let resolved = config.budgets.resolve();
    assert_eq!(resolved.session.max_tokens, Some(50_000));
    assert_eq!(resolved.session.max_turns, Some(10));
    assert_eq!(resolved.session.max_wall_clock_ms, Some(3_600_000));
    assert_eq!(resolved.agent.max_tokens, Some(5_000));
    assert_eq!(resolved.agent.max_turns, Some(2));
    assert_eq!(resolved.agent.max_wall_clock_ms, Some(60_000));
    let pricing = resolved.pricing.unwrap();
    assert_eq!(pricing.input_per_mtok, 3.0);
    assert_eq!(pricing.output_per_mtok, 15.0);
    assert_eq!(pricing.cache_read_per_mtok, 0.3);
    assert_eq!(pricing.cache_write_per_mtok, 3.75);
}

#[test]
fn budgets_defaults_are_unlimited_and_zero_is_disabled() {
    let config: Config = toml::from_str(
        r#"
[budgets.session]
max_tokens = 0
max_turns = 0
"#,
    )
    .unwrap();
    let resolved = config.budgets.resolve();
    assert_eq!(resolved.session.max_tokens, None);
    assert_eq!(resolved.session.max_turns, None);
    assert!(resolved.agent.is_empty());
    assert!(resolved.pricing.is_none());
}

#[test]
fn budgets_section_rejects_unknown_fields() {
    let parsed: Result<Config, _> = toml::from_str(
        r#"
[budgets.session]
unknown_knob = 1
"#,
    );
    assert!(parsed.is_err());
    let parsed: Result<Config, _> = toml::from_str(
        r#"
[budgets]
mystery = true
"#,
    );
    assert!(parsed.is_err());
}

#[test]
fn budgets_section_merges_global_project_and_managed() {
    let global: Config = toml::from_str(
        r#"
[budgets.session]
max_tokens = 1000
max_turns = 5

[budgets.agent]
max_tokens = 100
"#,
    )
    .unwrap();
    let project: Config = toml::from_str(
        r#"
[budgets.session]
max_tokens = 2000

[budgets.agent]
max_wall_clock_seconds = 30

[budgets.pricing]
input_per_mtok = 1.0
"#,
    )
    .unwrap();
    let merged = merge(&[(Layer::Global, global), (Layer::Project, project)]);
    assert_eq!(merged.budgets.session.max_tokens, Some(2000));
    assert_eq!(merged.budgets.session.max_turns, Some(5));
    assert_eq!(merged.budgets.agent.max_tokens, Some(100));
    assert_eq!(merged.budgets.agent.max_wall_clock_seconds, Some(30));
    let pricing = merged.budgets.pricing.clone().unwrap();
    assert_eq!(pricing.input_per_mtok, Some(1.0));
    assert_eq!(pricing.output_per_mtok, None);

    let managed: Config = toml::from_str(
        r#"
[budgets.session]
max_tokens = 999999
"#,
    )
    .unwrap();
    let managed_merged = merge(&[
        (
            Layer::Global,
            toml::from_str::<Config>("[budgets.session]\nmax_turns = 3\n").unwrap(),
        ),
        (Layer::Managed, managed),
    ]);
    assert_eq!(managed_merged.budgets.session.max_tokens, Some(999_999));
    // Managed replaces the whole section (global turns do not leak through).
    assert_eq!(managed_merged.budgets.session.max_turns, None);
}
