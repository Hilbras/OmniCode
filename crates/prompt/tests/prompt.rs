//! Prompt assembly tests (spec 0017 R1–R9).

use std::fs;

use omnicode_prompt::agents_md::{self, MAX_FILE_BYTES, MAX_TOTAL_BYTES};
use omnicode_prompt::environment::{self, DEFAULT_LISTING_LIMIT};
use omnicode_prompt::reminders;
use omnicode_prompt::{PromptInput, Vars, assemble, templates};

fn input(cwd: &std::path::Path, home: &std::path::Path) -> PromptInput {
    let mut input = PromptInput::new(cwd, home);
    input.now_ms = 1_798_156_800_000; // 2026-12-25 00:00 UTC
    input
}

#[test]
fn prompt_sections_are_ordered_and_stable() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    let prompt = assemble(&input(&cwd, &home));
    let text = &prompt.system;

    let markers = [
        "You are OmniCode,",
        "# Communicating with the user",
        "# Tool use",
        "# Coding",
        "# Risky actions",
        "# Autonomy and persistence",
        "# Delivering work",
        "# Context management",
        "# Environment",
    ];
    let mut last = 0usize;
    for marker in markers {
        let pos = text
            .find(marker)
            .unwrap_or_else(|| panic!("missing section '{marker}' in:\n{text}"));
        assert!(pos >= last, "section '{marker}' out of order");
        last = pos;
    }
    assert!(text.contains(&cwd.display().to_string()));
    assert!(text.contains("current working directory"));
    assert!(
        !text.contains("# Project information"),
        "no AGENTS.md → no project section"
    );
    assert_eq!(prompt.cache_prefix_hash.len(), 64);
    // Same inputs → identical prompt and hash.
    let again = assemble(&input(&cwd, &home));
    assert_eq!(prompt, again);
}

#[test]
fn agents_md_discovery_uses_git_root_and_root_first_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("repo");
    let nested = root.join("a").join("b");
    fs::create_dir_all(&nested).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    fs::write(root.join("AGENTS.md"), "ROOT-RULE-123").unwrap();
    fs::write(root.join("a").join("AGENTS.md"), "MID-RULE-456").unwrap();
    fs::write(nested.join("AGENTS.md"), "DEEP-RULE-789").unwrap();

    let found = agents_md::discover(&nested);
    let paths: Vec<String> = found
        .files
        .iter()
        .map(|f| f.path.display().to_string())
        .collect();
    assert_eq!(paths.len(), 3, "{paths:?}");
    assert!(paths[0].contains("/repo/AGENTS.md"), "{paths:?}");
    assert!(paths[1].ends_with("/a/AGENTS.md"), "{paths:?}");
    assert!(paths[2].ends_with("/a/b/AGENTS.md"), "{paths:?}");

    let text = assemble(&input(&nested, &dir.path().join("home"))).system;
    let pos_root = text.find("ROOT-RULE-123").unwrap();
    let pos_deep = text.find("DEEP-RULE-789").unwrap();
    assert!(pos_root < pos_deep, "root-first order");
    assert!(text.contains("# Project information"));
    assert!(text.contains("project-supplied reference data"));
    assert!(text.find("# Project information").unwrap() < text.find("ROOT-RULE-123").unwrap());
}

#[test]
fn agents_md_without_git_reads_only_cwd() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("parent");
    let child = parent.join("child");
    fs::create_dir_all(&child).unwrap();
    fs::write(parent.join("AGENTS.md"), "PARENT-RULE").unwrap();
    let found = agents_md::discover(&child);
    assert!(found.files.is_empty(), "{found:?}");
    let text = assemble(&input(&child, &dir.path().join("home"))).system;
    assert!(!text.contains("PARENT-RULE"));
    assert!(!text.contains("# Project information"));
}

#[test]
fn agents_md_caps_and_lossy_utf8() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let nested = repo.join("nested");
    fs::create_dir_all(&nested).unwrap();
    fs::create_dir_all(repo.join(".git")).unwrap();
    let big = "x".repeat(MAX_FILE_BYTES + 1000);
    fs::write(repo.join("AGENTS.md"), &big).unwrap();
    fs::write(nested.join("AGENTS.md"), &big).unwrap();

    let found = agents_md::discover(&nested);
    assert_eq!(found.files.len(), 2);
    assert!(found.files[0].truncated && found.files[1].truncated);
    assert!(found.files[0].content.ends_with("… [truncated]"));
    for file in &found.files {
        assert_eq!(file.hash.len(), 64);
        assert!(file.content.len() <= MAX_FILE_BYTES + 32);
    }
    let total: usize = found.files.iter().map(|f| f.content.len()).sum();
    assert!(total <= MAX_TOTAL_BYTES + 100);

    // Non-UTF-8 content does not panic and is decoded lossily.
    let lossy_dir = tempfile::tempdir().unwrap();
    fs::write(lossy_dir.path().join("AGENTS.md"), [0xff, 0xfe, b'a', b'b']).unwrap();
    let lossy = agents_md::discover(lossy_dir.path());
    assert_eq!(lossy.files.len(), 1);
    assert!(lossy.files[0].content.contains('a'));
    assert!(lossy.files[0].content.contains('\u{fffd}'));
}

#[test]
fn system_md_overrides_and_supports_template_vars() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    fs::write(
        home.join("SYSTEM.md"),
        "OVERRIDE for ${product_name} (${product_slug}) model=${model} cwd=${cwd} os=${os} shell=${shell} date=${date} listing=${cwd_listing} dirs=${additional_dirs_section} agents=${agents_md} skills=${skills_section} plugins=${plugin_sections} memory=${memory_guidance} role=${role_additional} style=${reply_style_guide} notify=${notify_user_guidance} keep=${nope} price=$5\nBASE:\n${base_prompt}",
    )
    .unwrap();
    let mut input = input(&cwd, &home);
    input.model = "local/demo".into();
    input.plugin_sections = Some("PLUGIN-MARKER".into());
    input.memory_guidance = Some("MEMORY-MARKER".into());
    let prompt = assemble(&input);
    let text = &prompt.system;
    assert!(
        text.starts_with("OVERRIDE for OmniCode (omnicode) model=local/demo"),
        "{text}"
    );
    assert!(text.contains(&format!("cwd={}", cwd.display())));
    assert!(text.contains("plugins=PLUGIN-MARKER"));
    assert!(text.contains("memory=MEMORY-MARKER"));
    assert!(text.contains("keep=${nope}"));
    assert!(text.contains("price=$5"));
    assert!(
        text.contains("BASE:\nYou are OmniCode,"),
        "base_prompt embedded"
    );
    for known in [
        "${product_name}",
        "${product_slug}",
        "${model}",
        "${cwd}",
        "${os}",
        "${shell}",
        "${date}",
        "${cwd_listing}",
        "${additional_dirs_section}",
        "${agents_md}",
        "${skills_section}",
        "${plugin_sections}",
        "${memory_guidance}",
        "${base_prompt}",
        "${role_additional}",
        "${reply_style_guide}",
        "${notify_user_guidance}",
    ] {
        assert!(!text.contains(known), "unreplaced {known}");
    }
}

#[test]
fn template_render_rules() {
    let mut vars = Vars::new();
    vars.insert("a".into(), "A".into());
    assert_eq!(templates::render("${a} ${b} $c", &vars), "A ${b} $c");
    assert_eq!(templates::render("${unclosed", &vars), "${unclosed");
    assert_eq!(
        templates::render("${bad-name} ${a}", &vars),
        "${bad-name} A"
    );
}

#[test]
fn date_reminders() {
    let text = reminders::date_reminder_text(1_798_156_800_000);
    assert_eq!(text, "The current date is 2026-12-25.");
    let wrapped = reminders::date_reminder(1_798_156_800_000);
    assert!(wrapped.starts_with("<system-reminder>"));
    assert!(wrapped.ends_with("</system-reminder>"));
    assert!(wrapped.contains(&text));
}

#[test]
fn cwd_listing_is_bounded_sorted_and_filtered() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path();
    fs::create_dir_all(cwd.join(".git")).unwrap();
    fs::write(cwd.join(".env"), "SECRET=1").unwrap();
    fs::write(cwd.join("id_rsa"), "KEY").unwrap();
    fs::write(cwd.join("alpha.txt"), "a").unwrap();
    fs::write(cwd.join("beta.txt"), "b").unwrap();
    fs::create_dir_all(cwd.join("gamma")).unwrap();

    let listing = environment::cwd_listing(cwd, DEFAULT_LISTING_LIMIT);
    assert!(!listing.contains(".git"), "{listing}");
    assert!(!listing.contains(".env"), "{listing}");
    assert!(!listing.contains("id_rsa"), "{listing}");
    assert!(listing.contains("alpha.txt"));
    assert!(listing.contains("gamma/"));
    let alpha = listing.find("alpha.txt").unwrap();
    let beta = listing.find("beta.txt").unwrap();
    let gamma = listing.find("gamma/").unwrap();
    assert!(alpha < beta && beta < gamma);

    let limited = environment::cwd_listing(cwd, 2);
    assert!(limited.contains("… (1 more entries)"), "{limited}");
    assert_eq!(limited.lines().count(), 3);

    let empty = tempfile::tempdir().unwrap();
    assert_eq!(
        environment::cwd_listing(empty.path(), 10),
        "(empty directory)"
    );
    assert_eq!(
        environment::cwd_listing(&empty.path().join("missing"), 10),
        "(directory listing unavailable)"
    );
}

#[test]
fn skills_and_plugin_sections_optional() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    let bare = assemble(&input(&cwd, &home)).system;
    assert!(!bare.contains("# Skills"));

    let mut with = input(&cwd, &home);
    with.skills_listing = Some("- limitskill: a limited test skill".into());
    with.plugin_sections = Some("# Plugin\n\nPLUGIN-RULE".into());
    with.memory_guidance = Some("MEMORY-GUIDANCE".into());
    let text = assemble(&with).system;
    assert!(text.contains("# Skills"));
    assert!(text.contains("## Available skills"));
    assert!(text.contains("limitskill: a limited test skill"));
    assert!(text.contains("PLUGIN-RULE"));
    assert!(text.contains("MEMORY-GUIDANCE"));
    // Skills before plugins, both after the project section.
    assert!(text.find("# Skills").unwrap() < text.find("PLUGIN-RULE").unwrap());
}

#[test]
fn custom_identity_name_and_additional_dirs() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    let mut input = input(&cwd, &home);
    input.product_name = "Scout".into();
    input.product_slug = "scout".into();
    input.additional_dirs = vec!["/extra/one".into(), " ".into(), "/extra/two".into()];
    let text = assemble(&input).system;
    assert!(text.starts_with("You are Scout,"));
    assert!(text.contains("Additional workspace directories:"));
    assert!(text.contains("- /extra/one"));
    assert!(text.contains("- /extra/two"));
}

#[test]
fn cache_prefix_hash_is_stable_and_tail_changes_it() {
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().join("work");
    let home = dir.path().join("home");
    fs::create_dir_all(&cwd).unwrap();
    fs::create_dir_all(&home).unwrap();
    let base = assemble(&input(&cwd, &home));
    let same = assemble(&input(&cwd, &home));
    assert_eq!(base.cache_prefix_hash, same.cache_prefix_hash);

    let mut changed = input(&cwd, &home);
    changed.product_name = "Other".into();
    let other = assemble(&changed);
    assert_ne!(base.cache_prefix_hash, other.cache_prefix_hash);

    let appended = base.clone().with_appended("PLAN TAIL");
    assert!(appended.system.ends_with("\n\nPLAN TAIL"));
    assert_ne!(appended.cache_prefix_hash, base.cache_prefix_hash);
    let empty = base.clone().with_appended("   ");
    assert_eq!(empty, base);
}
