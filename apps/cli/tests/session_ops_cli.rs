//! Top-level session alias commands (spec 0027a): `fork`, `export`,
//! `import`, `apply` and `import-apply` against a temp home.

use std::path::Path;
use std::process::{Command, Output};

use serde_json::Value;

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_omnicode"))
        .arg("--home")
        .arg(home)
        .args(args)
        .env_remove("OMNICODE_HOME")
        .env_remove("OMNICODE_MANAGED_CONFIG")
        .env_remove("OMNICODE_EXPORT_PASSWORD")
        .output()
        .expect("binary runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).to_string()
}

fn create_session(home: &Path, title: &str) -> String {
    let output = run(home, &["session", "create", "--title", title]);
    assert!(output.status.success(), "{}", stderr(&output));
    let value: Value = serde_json::from_slice(&output.stdout).expect("session JSON");
    value["id"].as_str().expect("id").to_string()
}

#[test]
fn fork_export_import_round_trip_and_overwrite_rules() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let id = create_session(&home, "Export me");

    let forked = run(&home, &["fork", &id]);
    assert!(forked.status.success(), "{}", stderr(&forked));
    let meta: Value = serde_json::from_slice(&forked.stdout).expect("fork meta");
    let fork_id = meta["id"].as_str().expect("fork id").to_string();
    assert_ne!(fork_id, id);
    assert_eq!(meta["forked_from"], id.as_str());

    let zip = dir.path().join("out.zip");
    let zip_arg = zip.to_str().unwrap();
    let exported = run(&home, &["export", &id, "-o", zip_arg]);
    assert!(exported.status.success(), "{}", stderr(&exported));
    assert!(zip.is_file());
    assert!(stdout(&exported).contains("out.zip"));

    // Without -y an existing output is refused; with -y it is overwritten.
    let refused = run(&home, &["export", &id, "-o", zip_arg]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(
        stderr(&refused).contains("already exists"),
        "{}",
        stderr(&refused)
    );
    let overwritten = run(&home, &["export", &id, "-o", zip_arg, "-y"]);
    assert!(overwritten.status.success(), "{}", stderr(&overwritten));

    // Debug ZIP variant.
    let debug_zip = dir.path().join("debug.zip");
    let debug_arg = debug_zip.to_str().unwrap();
    let debug = run(&home, &["export", &id, "--debug", "-o", debug_arg]);
    assert!(debug.status.success(), "{}", stderr(&debug));
    assert!(debug_zip.is_file());

    // clap conflict: --debug cannot combine with --encrypt or --include-blobs.
    let conflict = run(&home, &["export", &id, "--debug", "--encrypt"]);
    assert_eq!(conflict.status.code(), Some(2));
    let conflict = run(&home, &["export", &id, "--debug", "--include-blobs"]);
    assert_eq!(conflict.status.code(), Some(2));

    // `import <zip>` re-imports the archive (the session id conflicts unless --force).
    let conflict_import = run(&home, &["import", zip_arg]);
    assert_eq!(conflict_import.status.code(), Some(1));
    let imported = run(&home, &["import", zip_arg, "--force"]);
    assert!(imported.status.success(), "{}", stderr(&imported));
    let doc: Value = serde_json::from_slice(&imported.stdout).expect("import JSON");
    assert_eq!(doc["session_id"], id.as_str());

    // `import` into a fresh home creates the session from the archive.
    let fresh = dir.path().join("fresh");
    std::fs::create_dir_all(&fresh).unwrap();
    let fresh_import = run(&fresh, &["import", zip_arg]);
    assert!(fresh_import.status.success(), "{}", stderr(&fresh_import));
    let fresh_doc: Value = serde_json::from_slice(&fresh_import.stdout).expect("import JSON");
    assert_eq!(fresh_doc["session_id"], id.as_str());
}

#[test]
fn transfer_apply_and_import_apply_semantics() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let id = create_session(&home, "Transfer me");
    let forked = run(&home, &["fork", &id]);
    assert!(forked.status.success(), "{}", stderr(&forked));
    let meta: Value = serde_json::from_slice(&forked.stdout).expect("fork meta");
    let fork_id = meta["id"].as_str().expect("fork id").to_string();

    let transfer = dir.path().join("transfer.json");
    let transfer_arg = transfer.to_str().unwrap();
    let exported = run(
        &home,
        &["session", "transfer-export", &id, "-o", transfer_arg],
    );
    assert!(exported.status.success(), "{}", stderr(&exported));
    assert!(transfer.is_file());

    // apply merges the transfer into the forked target session.
    let applied = run(&home, &["apply", transfer_arg, "--target", &fork_id]);
    assert!(applied.status.success(), "{}", stderr(&applied));
    let report: Value = serde_json::from_slice(&applied.stdout).expect("apply report");
    assert_eq!(report["session_id"], fork_id.as_str());
    assert!(report.get("appended").is_some(), "{report}");

    // import-apply accepts the same transfer document.
    let imported_apply = run(&home, &["import-apply", transfer_arg, "--target", &fork_id]);
    assert!(
        imported_apply.status.success(),
        "{}",
        stderr(&imported_apply)
    );

    // `import <transfer.json>` imports it as a new session (conflicts on the
    // existing id unless --force).
    let conflict = run(&home, &["import", transfer_arg]);
    assert_eq!(conflict.status.code(), Some(1));
    let forced = run(&home, &["import", transfer_arg, "--force"]);
    assert!(forced.status.success(), "{}", stderr(&forced));
    let meta: Value = serde_json::from_slice(&forced.stdout).expect("meta JSON");
    assert_eq!(meta["id"], id.as_str());

    // legacy JSON export round trip via `import`.
    let legacy = run(&home, &["session", "export", &id]);
    assert!(legacy.status.success(), "{}", stderr(&legacy));
    let legacy_file = dir.path().join("legacy.json");
    std::fs::write(&legacy_file, &legacy.stdout).unwrap();
    let legacy_import = run(&home, &["import", legacy_file.to_str().unwrap()]);
    assert!(legacy_import.status.success(), "{}", stderr(&legacy_import));
    let legacy_meta: Value = serde_json::from_slice(&legacy_import.stdout).expect("legacy meta");
    assert!(legacy_meta["id"].is_string(), "{legacy_meta}");

    // A ZIP is not a transfer document.
    let zip = dir.path().join("archive.zip");
    let zip_arg = zip.to_str().unwrap();
    let zipped = run(&home, &["export", &id, "-o", zip_arg]);
    assert!(zipped.status.success(), "{}", stderr(&zipped));
    let apply_zip = run(&home, &["apply", zip_arg]);
    assert_eq!(apply_zip.status.code(), Some(1));
    assert!(
        stderr(&apply_zip).contains("expects a transfer document"),
        "{}",
        stderr(&apply_zip)
    );
    let import_apply_zip = run(&home, &["import-apply", zip_arg, "--target", &fork_id]);
    assert_eq!(import_apply_zip.status.code(), Some(1));
    assert!(
        stderr(&import_apply_zip).contains("applies to transfer documents"),
        "{}",
        stderr(&import_apply_zip)
    );
    // import-apply on a zip without --target imports it.
    let fresh = dir.path().join("fresh");
    std::fs::create_dir_all(&fresh).unwrap();
    let import_apply_zip = run(&fresh, &["import-apply", zip_arg]);
    assert!(
        import_apply_zip.status.success(),
        "{}",
        stderr(&import_apply_zip)
    );
}
