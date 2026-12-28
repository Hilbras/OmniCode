//! Prompt-surface snapshot gate tests (spec 0042b).

use std::path::Path;

use omnicode_sdk::prompt_surface::{
    MODEL_FAMILIES, PINNED_CWD, PINNED_HOME, PINNED_NOW_MS, SURFACES, SurfaceCase, check_fixtures,
    matrix, render, render_all, render_meta, write_fixtures, write_or_check,
};

fn repo_fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../specs/prompt-surface")
}

#[test]
fn matrix_has_30_unique_cases_with_expected_names() {
    let cases = matrix();
    assert_eq!(cases.len(), 30);
    assert_eq!(SURFACES.len(), 5);
    assert_eq!(MODEL_FAMILIES.len(), 3);
    let mut slugs: Vec<String> = cases.iter().map(SurfaceCase::slug).collect();
    slugs.sort();
    slugs.dedup();
    assert_eq!(slugs.len(), 30);
    for surface in SURFACES {
        for family in MODEL_FAMILIES {
            assert!(slugs.contains(&format!("{surface}.{family}")));
            assert!(slugs.contains(&format!("{surface}.{family}-code")));
        }
    }
    assert!(SurfaceCase::new("cli", "anthropic", false).is_some());
    assert!(SurfaceCase::new("desktop", "anthropic", false).is_none());
    assert!(SurfaceCase::new("cli", "mistral", false).is_none());
}

#[test]
fn render_twice_is_byte_identical_and_pinned() {
    for case in matrix() {
        let first = render(case);
        let second = render(case);
        assert_eq!(first, second, "unstable render for {}", case.slug());
        assert!(!first.system_md.trim().is_empty());
        assert!(first.tools_json.ends_with('\n'));
        let meta = render_meta(case);
        assert_eq!(meta["surface"], case.surface);
        assert_eq!(meta["family"], case.family);
        assert_eq!(meta["code_workspace"], case.code_workspace);
        assert_eq!(meta["pinned"]["cwd"], PINNED_CWD);
        assert_eq!(meta["pinned"]["home"], PINNED_HOME);
        assert_eq!(meta["pinned"]["now_ms"], PINNED_NOW_MS);
        assert_eq!(meta["skills"], "absent");
        assert_eq!(meta["plugins"], "absent");
        assert_eq!(meta["memory"], "absent");
        assert!(meta["tools_count"].as_u64().unwrap() > 0);
        assert!(
            !first.system_md.contains("AGENTS.md"),
            "no project AGENTS.md should leak into fixtures"
        );
    }
}

#[test]
fn render_all_is_stable() {
    assert_eq!(render_all(), render_all());
}

#[test]
fn write_check_and_tampered_fixture_drift() {
    let dir = tempfile::tempdir().unwrap();
    let written = write_fixtures(dir.path()).unwrap();
    assert_eq!(written, 30);
    assert!(check_fixtures(dir.path()).is_ok());
    assert!(
        write_or_check(dir.path(), true)
            .unwrap()
            .contains("30 cases")
    );

    // Tamper one fixture: --check must fail with a compact summary.
    let target = dir.path().join("cli.anthropic").join("system.md");
    let mut text = std::fs::read_to_string(&target).unwrap();
    text.push_str("tampered\n");
    std::fs::write(&target, text).unwrap();
    let drift = check_fixtures(dir.path()).unwrap_err();
    assert_eq!(drift.len(), 1, "{drift:?}");
    assert!(drift[0].starts_with("cli.anthropic/system.md: differs"));
    assert!(drift[0].contains("line count"));
    let err = write_or_check(dir.path(), true).unwrap_err();
    assert!(err.contains("prompt surface stale"), "{err}");
    assert!(err.contains("cli.anthropic/system.md"), "{err}");

    // Missing file is reported as missing and regenerates cleanly.
    std::fs::remove_file(dir.path().join("cron.google-code").join("meta.json")).unwrap();
    let drift = check_fixtures(dir.path()).unwrap_err();
    assert!(
        drift
            .iter()
            .any(|line| line.contains("cron.google-code/meta.json: missing"))
    );
    write_fixtures(dir.path()).unwrap();
    assert!(check_fixtures(dir.path()).is_ok());
}

#[test]
fn committed_fixtures_match_production_render() {
    let root = repo_fixtures();
    assert!(root.is_dir(), "run `omnicode sdk prompt-surface` first");
    check_fixtures(&root).unwrap_or_else(|drift| {
        panic!(
            "committed prompt-surface fixtures are stale:\n{}",
            drift.join("\n")
        )
    });
    assert_eq!(
        std::fs::read_dir(&root)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_dir())
            .count(),
        30
    );
}
