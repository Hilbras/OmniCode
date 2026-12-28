//! Skills acceptance tests: discovery, priority, ambiguity, catalog, activation, lock, scan.

use std::fs;
use std::path::Path;

use omnicode_skills::discovery::discover;
use omnicode_skills::lock::{LockFile, Mismatch};
use omnicode_skills::roots::{SkillRoot, default_roots, project_roots};
use omnicode_skills::types::SkillSource;
use omnicode_skills::{ActivateError, Catalog, catalog::SkillSummary};

fn write_skill(root: &Path, dir: &str, name: &str, desc: &str, body: &str) {
    let d = root.join(dir);
    fs::create_dir_all(&d).unwrap();
    fs::write(
        d.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {desc}\n---\n{body}\n"),
    )
    .unwrap();
}

#[test]
fn discovers_from_project_and_user_roots_with_priority() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    fs::create_dir_all(&proj).unwrap();
    write_skill(
        &home.join("skills"),
        "alpha",
        "alpha",
        "user alpha",
        "user body",
    );
    write_skill(
        &proj.join(".omnicode/skills"),
        "beta",
        "beta",
        "project beta",
        "project body",
    );
    write_skill(
        &proj.join(".agents/skills"),
        "gamma",
        "gamma",
        "generic gamma",
        "g body",
    );
    let roots = default_roots(&home, &proj, &[]);
    let found = discover(&roots).unwrap();
    let names: Vec<&str> = found.skills.iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["alpha", "beta", "gamma"]);
    let alpha = found.get("alpha").unwrap();
    assert_eq!(alpha.source, SkillSource::User);
    assert_eq!(alpha.trust, omnicode_skills::Trust::Trusted);
    let beta = found.get("beta").unwrap();
    assert_eq!(beta.trust, omnicode_skills::Trust::Untrusted);
}

#[test]
fn user_roots_use_omnicode_home_skills_and_official_agents_dir() {
    let tmp = tempfile::tempdir().unwrap();
    let omni_home = tmp.path().join(".omnicode");
    let os_home = tmp.path();
    fs::create_dir_all(&omni_home).unwrap();
    write_skill(
        &os_home.join(".agents/skills"),
        "generic",
        "generic",
        "official generic skill",
        "body",
    );
    let roots = default_roots(&omni_home, &tmp.path().join("proj"), &[]);
    let paths: Vec<_> = roots.iter().map(|r| r.path.clone()).collect();
    assert!(paths.contains(&omni_home.join("skills")), "{paths:?}");
    assert!(paths.contains(&os_home.join(".agents/skills")), "{paths:?}");
    // The old `~/.omnicode/.omnicode/skills` double-nesting is gone.
    assert!(
        !paths
            .iter()
            .any(|p| p.ends_with(".omnicode/.omnicode/skills"))
    );
    let found = discover(&roots).unwrap();
    assert!(found.get("generic").is_some());
}

#[test]
fn project_skill_shadows_user_skill_of_same_name() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let proj = tmp.path().join("proj");
    fs::create_dir_all(&proj).unwrap();
    write_skill(&home.join("skills"), "dup", "dup", "user version", "user");
    write_skill(
        &proj.join(".omnicode/skills"),
        "dup",
        "dup",
        "project version",
        "project",
    );
    let found = discover(&default_roots(&home, &proj, &[])).unwrap();
    assert_eq!(found.skills.len(), 1);
    assert_eq!(found.skills[0].description, "project version");
    assert_eq!(found.shadowed.len(), 1);
    assert_eq!(found.shadowed[0].description, "user version");
}

#[test]
fn same_priority_conflict_is_ambiguous_and_identical_is_deduped() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    write_skill(&a, "one", "one", "desc A", "body A");
    write_skill(&b, "one", "one", "desc B", "body B");
    let roots = vec![
        SkillRoot::new(&a, SkillSource::Extra, 10),
        SkillRoot::new(&b, SkillSource::Extra, 10),
    ];
    let found = discover(&roots).unwrap();
    assert!(found.skills.is_empty());
    assert_eq!(found.ambiguous.len(), 1);
    assert_eq!(found.ambiguous[0].0, "one");

    // identical copies at same priority dedupe to one, not ambiguous
    write_skill(&b, "one", "one", "desc A", "body A");
    let found = discover(&roots).unwrap();
    assert_eq!(found.skills.len(), 1);
    assert!(found.ambiguous.is_empty());
}

#[test]
fn catalog_prompt_falls_back_to_names_over_budget() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("skills");
    write_skill(&root, "long-one", "long-one", &"word ".repeat(80), "b");
    write_skill(&root, "hidden", "hidden", "no model", "b");
    // disable model invocation on hidden
    fs::write(
        root.join("hidden/SKILL.md"),
        "---\nname: hidden\ndescription: no model\ndisable-model-invocation: true\n---\nb",
    )
    .unwrap();
    let roots = vec![SkillRoot::new(&root, SkillSource::User, 1)];
    let cat = Catalog::new(discover(&roots).unwrap().skills);
    let full = cat.prompt_block(10_000);
    assert!(full.contains("long-one:"));
    assert!(!full.contains("hidden"));
    let compact = cat.prompt_block(120);
    assert!(compact.contains("long-one ("));
    assert!(!compact.contains("word word"));
}

#[test]
fn model_listing_groups_by_scope_and_respects_budget_and_invocation_flag() {
    let tmp = tempfile::tempdir().unwrap();
    let user = tmp.path().join("user");
    let proj = tmp.path().join("proj");
    write_skill(&user, "u1", "u1", "user skill", "body");
    write_skill(&proj, "p1", "p1", "project skill", "body");
    fs::write(
        proj.join("p1/SKILL.md"),
        "---\nname: p1\ndescription: project skill\nwhen_to_use: when testing\n---\nbody\n",
    )
    .unwrap();
    write_skill(&proj, "hidden", "hidden", "no model", "body");
    fs::write(
        proj.join("hidden/SKILL.md"),
        "---\nname: hidden\ndescription: no model\ndisable-model-invocation: true\n---\nbody\n",
    )
    .unwrap();
    let roots = vec![
        SkillRoot::new(&proj, SkillSource::Project, 2),
        SkillRoot::new(&user, SkillSource::User, 1),
    ];
    let cat = Catalog::new(discover(&roots).unwrap().skills);
    let listing = cat.model_listing(10_000);
    assert!(listing.starts_with("DISREGARD any earlier skill listings."));
    assert!(listing.contains("### Project"), "{listing}");
    assert!(listing.contains("### User"), "{listing}");
    assert!(listing.contains("- p1: project skill"), "{listing}");
    assert!(listing.contains("When to use: when testing"), "{listing}");
    assert!(listing.contains("Path: "), "{listing}");
    assert!(!listing.contains("hidden"), "{listing}");
    assert!(listing.find("### Project").unwrap() < listing.find("### User").unwrap());
    // Tiny budget falls back to compact names/paths and never panics.
    let compact = cat.model_listing(120);
    assert!(compact.contains("- p1 ("), "{compact}");
    assert!(!compact.contains("project skill"), "{compact}");
}

#[test]
fn activation_record_carries_tool_grants() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("skills");
    fs::create_dir_all(root.join("limited")).unwrap();
    fs::write(
        root.join("limited/SKILL.md"),
        "---\nname: limited\ndescription: d\nallowed-tools: Read, Grep\ndisallowed-tools: Bash\n---\nbody\n",
    )
    .unwrap();
    let roots = vec![SkillRoot::new(&root, SkillSource::User, 1)];
    let cat = Catalog::new(discover(&roots).unwrap().skills);
    let act = cat.activate("limited", "", "model-tool").unwrap();
    assert_eq!(
        act.record["allowed_tools"],
        serde_json::json!(["Read", "Grep"])
    );
    assert_eq!(act.record["disallowed_tools"], serde_json::json!(["Bash"]));
}

#[test]
fn activation_wraps_untrusted_body_and_emits_record() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("skills");
    write_skill(&root, "demo", "demo", "demo desc", "Do the thing");
    let roots = vec![SkillRoot::new(&root, SkillSource::Project, 1)];
    let cat = Catalog::new(discover(&roots).unwrap().skills);
    let act = cat.activate("demo", "arg1", "user-slash").unwrap();
    assert!(
        act.block
            .contains("<skill-content name=\"demo\" source=\"project\" trust=\"untrusted\">")
    );
    assert!(act.block.contains("Do the thing"));
    assert!(act.block.contains("Arguments: arg1"));
    assert_eq!(act.record["kind"], "skill_activated");
    assert_eq!(act.record["trigger"], "user-slash");
    assert!(cat.activate("nope", "", "model-tool").is_none());
}

#[test]
fn lock_roundtrip_and_mismatch_detection() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("skills");
    write_skill(&root, "demo", "demo", "d", "original body");
    let roots = vec![SkillRoot::new(&root, SkillSource::User, 1)];
    let cat = Catalog::new(discover(&roots).unwrap().skills);
    let lock = LockFile::from_catalog(&cat).unwrap();
    assert!(lock.verify(&cat).unwrap().is_empty());
    let lock_path = tmp.path().join("skills-lock.json");
    lock.write(&lock_path).unwrap();
    let back = LockFile::read(&lock_path).unwrap();
    assert_eq!(lock, back);

    // change the body → Changed; add another → Added
    write_skill(&root, "demo", "demo", "d", "changed body");
    write_skill(&root, "other", "other", "o", "o body");
    let cat2 = Catalog::new(discover(&roots).unwrap().skills);
    let mm = back.verify(&cat2).unwrap();
    assert!(
        mm.iter()
            .any(|m| matches!(m, Mismatch::Changed { name, .. } if name == "demo"))
    );
    assert!(
        mm.iter()
            .any(|m| matches!(m, Mismatch::Added(n) if n == "other"))
    );
}

#[test]
fn summarises_and_project_roots_walk_to_git() {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    let sub = repo.join("crates/a");
    fs::create_dir_all(&sub).unwrap();
    fs::create_dir_all(repo.join(".git")).unwrap();
    write_skill(
        &repo.join(".omnicode/skills"),
        "root-skill",
        "root-skill",
        "d",
        "b",
    );
    let roots = project_roots(&sub);
    assert!(
        roots
            .iter()
            .any(|r| r.path == repo.join(".omnicode/skills"))
    );
    assert!(
        !roots
            .iter()
            .any(|r| r.path == tmp.path().join(".omnicode/skills"))
    );
    let found = discover(&roots).unwrap();
    let summary = SkillSummary::from(found.get("root-skill").unwrap());
    assert_eq!(summary.trust, "untrusted");
    assert_eq!(summary.source, "project");
}

#[test]
fn symlink_escape_is_skipped() {
    #[cfg(unix)]
    {
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside");
        write_skill(&outside, "x", "escaped", "d", "b");
        let root = tmp.path().join("root");
        fs::create_dir_all(&root).unwrap();
        std::os::unix::fs::symlink(outside.join("x"), root.join("escaped")).unwrap();
        let roots = vec![SkillRoot::new(&root, SkillSource::User, 1)];
        let found = discover(&roots).unwrap();
        assert!(found.skills.is_empty());
        assert!(found.skipped.iter().any(|(_, r)| r.contains("escapes")));
    }
}

#[test]
fn disable_model_invocation_blocks_model_tool_but_allows_user_slash() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("skills");
    write_skill(
        &root,
        "hidden",
        "hidden",
        "no model",
        "OPERATOR-FORBIDDEN-BODY",
    );
    // Rewrite frontmatter with disable-model-invocation: true.
    fs::write(
        root.join("hidden/SKILL.md"),
        "---\nname: hidden\ndescription: no model\ndisable-model-invocation: true\n---\nOPERATOR-FORBIDDEN-BODY\n",
    )
    .unwrap();
    let roots = vec![SkillRoot::new(&root, SkillSource::User, 1)];
    let cat = Catalog::new(discover(&roots).unwrap().skills);
    assert_eq!(cat.model_invocable().count(), 0);
    let err = cat.try_activate("hidden", "", "model-tool").unwrap_err();
    assert_eq!(err, ActivateError::ModelInvocationDisabled("hidden".into()));
    assert!(cat.activate("hidden", "", "model-tool").is_none());
    // User slash still works.
    let act = cat.activate("hidden", "", "user-slash").unwrap();
    assert!(act.block.contains("OPERATOR-FORBIDDEN-BODY"));
}

#[test]
fn roots_for_excludes_project_roots_when_untrusted() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join(".omnicode");
    let proj = tmp.path().join("proj");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&proj).unwrap();
    let trusted = omnicode_skills::roots_for(&home, &proj, &[], true);
    assert!(trusted.iter().any(|r| r.source == SkillSource::Project));
    let untrusted = omnicode_skills::roots_for(&home, &proj, &[], false);
    assert!(!untrusted.iter().any(|r| r.source == SkillSource::Project));
    assert!(untrusted.iter().any(|r| r.source == SkillSource::User));
}
