//! Additional workspace directories (spec 0023a R4): `/add-dir` local
//! persistence, path-policy inclusion and prompt context.

use std::fs;

use omnicode_config::parse_toml;
use omnicode_sdk::workspace;
use omnicode_tools::path_policy::{PathPolicy, PathVerdict};

#[test]
fn add_dir_local_toml_path_policy_and_prompt_context() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    let extra = dir.path().join("extra");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&work).unwrap();
    fs::create_dir_all(&extra).unwrap();
    fs::write(extra.join("shared.txt"), "shared\n").unwrap();
    fs::write(extra.join(".env"), "secret\n").unwrap();

    let listed = workspace::add_dir(&work, "../extra").unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0],
        fs::canonicalize(&extra).unwrap().to_string_lossy()
    );
    // Duplicate additions are ignored; local.toml remembers the entry.
    let again = workspace::add_dir(&work, "../extra").unwrap();
    assert_eq!(again.len(), 1);
    let local = fs::read_to_string(work.join(".omnicode/local.toml")).unwrap();
    assert!(local.contains("additional_dirs"), "{local}");
    assert!(local.contains("extra"), "{local}");
    assert_eq!(workspace::local_dirs(&work).unwrap().len(), 1);

    // Config `[workspace] additional_dirs` combines with local.toml.
    let config = parse_toml("[workspace]\nadditional_dirs = [\"../other\"]\n").unwrap();
    let dirs = workspace::additional_dirs(&config, &work);
    assert_eq!(dirs.len(), 2, "{dirs:?}");
    assert!(dirs.contains(&fs::canonicalize(&extra).unwrap()));

    // Path policy treats additional roots as inside (hard-deny still wins).
    let hard_deny = vec!["**/.env".to_string()];
    let policy = PathPolicy::new(&work, &home, &hard_deny).with_additional_roots(dirs);
    assert_eq!(policy.check("../extra/shared.txt"), PathVerdict::Inside);
    assert_eq!(policy.check("../extra/.env"), PathVerdict::HardDenied);
    assert_eq!(policy.check("../outside.txt"), PathVerdict::Outside);

    // Prompt input context lists the additional directories.
    let input = omnicode_sdk::prompt_runtime::prompt_input(&config, &work, &home, "m", 0, None);
    assert_eq!(input.additional_dirs.len(), 2);
    assert!(
        input
            .additional_dirs
            .iter()
            .any(|dir| dir.ends_with("extra")),
        "{:?}",
        input.additional_dirs
    );

    // Adding a missing path or file fails with a config error.
    assert!(workspace::add_dir(&work, "../missing-dir").is_err());
    assert!(workspace::add_dir(&work, "../extra/shared.txt").is_err());
}
