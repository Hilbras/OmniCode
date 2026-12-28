//! `$OMNICODE_HOME/SOUL.md` style-guide wiring (spec 0042c).

use std::fs;
use std::path::Path;

use omnicode_config::Config;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::{Harness, prompt_runtime};

fn prompt_for(home: &Path, cwd: &Path) -> String {
    let harness =
        Harness::with_options(HarnessOptions::new(home).with_cwd(cwd)).expect("harness opens");
    let handle = harness
        .create_session_in("soul", &cwd.display().to_string())
        .expect("session created");
    prompt_runtime::system_prompt_for(
        &handle,
        &Config::default(),
        cwd,
        "claude-sonnet-4-5",
        false,
        None,
        None,
    )
    .system
}

#[test]
fn soul_absent_yields_empty_guide() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let cwd = temp.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    assert_eq!(prompt_runtime::load_soul(&home), "");
    let system = prompt_for(&home, &cwd);
    assert!(!system.contains("SOUL-MARKER"));
}

#[test]
fn soul_injected_into_reply_style_guide() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let cwd = temp.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cwd).unwrap();
    fs::write(home.join("SOUL.md"), "Be terse.\nSOUL-MARKER-STYLE\n").unwrap();
    let guide = prompt_runtime::load_soul(&home);
    assert!(guide.contains("SOUL-MARKER-STYLE"), "{guide}");
    let system = prompt_for(&home, &cwd);
    assert!(system.contains("SOUL-MARKER-STYLE"), "{system}");
}

#[test]
fn soul_is_capped_at_4k_and_lossy() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("home");
    let cwd = temp.path().join("work");
    fs::create_dir_all(&home).unwrap();
    fs::create_dir_all(&cwd).unwrap();

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"SOUL-HEAD-MARKER\n");
    bytes.extend_from_slice(&vec![b'x'; 6000]);
    bytes.extend_from_slice(b"\nSOUL-TAIL-MARKER\n");
    fs::write(home.join("SOUL.md"), &bytes).unwrap();
    let guide = prompt_runtime::load_soul(&home);
    assert!(guide.contains("SOUL-HEAD-MARKER"));
    assert!(!guide.contains("SOUL-TAIL-MARKER"));
    assert!(
        guide.len() <= prompt_runtime::SOUL_MAX_BYTES,
        "guide len {}",
        guide.len()
    );
    let system = prompt_for(&home, &cwd);
    assert!(system.contains("SOUL-HEAD-MARKER"));
    assert!(!system.contains("SOUL-TAIL-MARKER"));

    // Invalid UTF-8 is replaced lossily, never panics.
    fs::write(home.join("SOUL.md"), b"\xff\xfeSOUL-LOSSY").unwrap();
    let guide = prompt_runtime::load_soul(&home);
    assert!(guide.contains("SOUL-LOSSY"), "{guide}");
    assert!(prompt_for(&home, &cwd).contains("SOUL-LOSSY"));
}
