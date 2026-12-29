//! `[image]` config section parse/merge tests (spec 0023c).

use omnicode_config::{Config, Layer, merge};

#[test]
fn image_section_parses_and_resolves() {
    let config: Config = toml::from_str(
        r#"
[image]
max_edge_px = 1234
read_byte_budget = 99999
"#,
    )
    .unwrap();
    let resolved = config.image.resolve();
    assert_eq!(resolved.max_edge_px, 1234);
    assert_eq!(resolved.read_byte_budget, 99_999);
    assert!(!config.image.is_empty());
}

#[test]
fn image_section_rejects_unknown_fields() {
    let parsed: Result<Config, _> = toml::from_str(
        r#"
[image]
unknown_knob = true
"#,
    );
    assert!(parsed.is_err());
}

#[test]
fn image_section_merges_global_project_and_managed() {
    let global: Config = toml::from_str(
        r#"
[image]
max_edge_px = 800
read_byte_budget = 100000
"#,
    )
    .unwrap();
    let project: Config = toml::from_str(
        r#"
[image]
read_byte_budget = 200000
"#,
    )
    .unwrap();
    let managed: Config = toml::from_str(
        r#"
[image]
max_edge_px = 1500
"#,
    )
    .unwrap();
    let merged = merge(&[
        (Layer::Global, global),
        (Layer::Project, project),
        (Layer::Managed, managed),
    ]);
    assert_eq!(merged.image.max_edge_px, Some(1500));
    // Managed takes its image section wholesale, so the unset project budget
    // does not leak through.
    assert_eq!(merged.image.read_byte_budget, None);

    let global_project = merge(&[
        (
            Layer::Global,
            toml::from_str::<Config>("[image]\nmax_edge_px = 800\nread_byte_budget = 100000\n")
                .unwrap(),
        ),
        (
            Layer::Project,
            toml::from_str::<Config>("[image]\nread_byte_budget = 200000\n").unwrap(),
        ),
    ]);
    assert_eq!(global_project.image.max_edge_px, Some(800));
    assert_eq!(global_project.image.read_byte_budget, Some(200_000));
}
