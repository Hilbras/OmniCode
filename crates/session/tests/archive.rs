//! Session archive/transfer/revert tests (spec 0023d): ZIP round-trip,
//! encryption, debug redaction, hash checks, transfer sanitize/conflicts.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Cursor, Read, Write};

use omnicode_session::{
    ARCHIVE_KIND_DEBUG, CONFLICT_SESSION_ID, ExportOptions, ImportConflictError, ImportOptions,
    MAIN_AGENT, SessionStore, SessionTransferError, is_encrypted,
};
use serde_json::json;

fn zip_entries(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut out = BTreeMap::new();
    for index in 0..archive.len() {
        let mut file = archive.by_index(index).unwrap();
        if file.is_dir() {
            continue;
        }
        let mut data = Vec::new();
        file.read_to_end(&mut data).unwrap();
        out.insert(file.name().to_string(), data);
    }
    out
}

fn rewrite_zip(entries: &BTreeMap<String, Vec<u8>>) -> Vec<u8> {
    let mut buffer = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buffer);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in entries {
            zip.start_file(name.as_str(), options).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }
    buffer.into_inner()
}

#[test]
fn zip_roundtrip_preserves_meta_events_hashes_plans_blobs_and_logs() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let store = SessionStore::open(&home).unwrap();
    let meta = store.create_in("Archive Me", "/proj").unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            json!({"text": "hello export"}),
        )
        .unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "assistant_message",
            json!({"text": "hi"}),
        )
        .unwrap();
    let sid_dir = home.join("sessions").join(&meta.id);
    fs::create_dir_all(sid_dir.join("agents/main/plans")).unwrap();
    fs::write(sid_dir.join("agents/main/plans/plan.md"), "# plan\n").unwrap();
    let before = store.blobs().put(b"snapshot data\n").unwrap();
    let after = store.blobs().put(b"other data\n").unwrap();
    fs::create_dir_all(sid_dir.join("history")).unwrap();
    let turn = json!({
        "turn_seq": 1,
        "files": [{
            "path": "/proj/file.txt",
            "before_hash": before,
            "after_hash": after,
            "op": "modified"
        }]
    });
    fs::write(sid_dir.join("history/turns.jsonl"), format!("{turn}\n")).unwrap();
    fs::create_dir_all(home.join("logs")).unwrap();
    fs::write(home.join("logs/omnicode.log"), "global line\n").unwrap();
    fs::create_dir_all(sid_dir.join("logs")).unwrap();
    fs::write(sid_dir.join("logs/omnicode.log"), "session line\n").unwrap();

    let output = dir.path().join("export.zip");
    let options = ExportOptions {
        output: output.clone(),
        include_blobs: true,
        include_global_log: true,
        password: None,
    };
    let result = store.export_archive(&meta.id, &options).unwrap();
    assert!(!result.encrypted);
    assert_eq!(result.manifest.kind, "session");
    let entries = zip_entries(&fs::read(&output).unwrap());
    for path in [
        "manifest.json",
        "meta.json",
        "state.json",
        "agents/main/wire.jsonl",
        "agents/main/plans/plan.md",
        "history/turns.jsonl",
        &format!("blobs/{before}"),
        &format!("blobs/{after}"),
        "logs/session/omnicode.log",
        "logs/global/omnicode.log",
    ] {
        assert!(entries.contains_key(path), "missing {path}");
    }
    assert_eq!(entries[&format!("blobs/{before}")], b"snapshot data\n");
    assert_eq!(entries["agents/main/plans/plan.md"], b"# plan\n");
    let manifest: serde_json::Value = serde_json::from_slice(&entries["manifest.json"]).unwrap();
    assert_eq!(manifest["kind"], "session");
    assert!(
        manifest["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|entry| entry["path"] == "meta.json"
                && entry["blake3"].as_str().unwrap().len() == 64)
    );

    let original_meta = store.open_session(&meta.id).unwrap();
    let original_records = store.records(&meta.id, MAIN_AGENT).unwrap();
    store.delete(&meta.id).unwrap();
    assert!(store.open_session(&meta.id).is_err());
    let imported = store
        .import_archive(&output, &ImportOptions::default())
        .unwrap();
    assert_eq!(imported.meta.id, meta.id);
    assert_eq!(imported.meta.title, "Archive Me");
    assert_eq!(imported.events, original_records.len());
    assert_eq!(imported.blobs, 2);
    assert_eq!(store.open_session(&meta.id).unwrap(), original_meta);
    assert_eq!(
        store.records(&meta.id, MAIN_AGENT).unwrap(),
        original_records
    );
    assert_eq!(
        fs::read(sid_dir.join("agents/main/plans/plan.md")).unwrap(),
        b"# plan\n"
    );
    assert!(sid_dir.join("history/turns.jsonl").is_file());
    assert!(store.blobs().has(&before));

    // Existing id is a typed conflict unless force replaces it.
    let error = store
        .import_archive(&output, &ImportOptions::default())
        .unwrap_err();
    assert!(matches!(
        error,
        SessionTransferError::ImportConflict(ImportConflictError { ref kind, .. })
            if kind == CONFLICT_SESSION_ID
    ));
    let forced = store
        .import_archive(
            &output,
            &ImportOptions {
                force: true,
                password: None,
            },
        )
        .unwrap();
    assert_eq!(forced.events, original_records.len());
    assert_eq!(
        store.records(&meta.id, MAIN_AGENT).unwrap().len(),
        original_records.len()
    );
}

#[test]
fn encrypted_export_roundtrip_and_wrong_password() {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    let meta = store.create("Encrypted").unwrap();
    store
        .append_event(
            &meta.id,
            MAIN_AGENT,
            "prompt_submitted",
            json!({"text": "secret archive"}),
        )
        .unwrap();
    let output = dir.path().join("enc.zip");
    let result = store
        .export_archive(
            &meta.id,
            &ExportOptions {
                output: output.clone(),
                include_blobs: false,
                include_global_log: false,
                password: Some("correct horse".into()),
            },
        )
        .unwrap();
    assert!(result.encrypted);
    let raw = fs::read(&output).unwrap();
    assert!(is_encrypted(&raw));

    let error = store
        .import_archive_bytes(&raw, &ImportOptions::default())
        .unwrap_err();
    assert!(matches!(error, SessionTransferError::PasswordRequired));
    let error = store
        .import_archive_bytes(
            &raw,
            &ImportOptions {
                force: false,
                password: Some("wrong".into()),
            },
        )
        .unwrap_err();
    assert!(matches!(error, SessionTransferError::WrongPassword));

    let other = SessionStore::open(dir.path().join("home2")).unwrap();
    let imported = other
        .import_archive_bytes(
            &raw,
            &ImportOptions {
                force: false,
                password: Some("correct horse".into()),
            },
        )
        .unwrap();
    assert_eq!(imported.meta.id, meta.id);
    let records = other.records(&meta.id, MAIN_AGENT).unwrap();
    assert!(
        records
            .iter()
            .any(|r| r.payload["text"] == "secret archive")
    );
}

#[test]
fn hash_mismatch_and_debug_archive_rules() {
    let dir = tempfile::tempdir().unwrap();
    let store = SessionStore::open(dir.path().join("home")).unwrap();
    let meta = store.create("Tamper").unwrap();
    store
        .append_event(&meta.id, MAIN_AGENT, "note", json!({"text": "one"}))
        .unwrap();
    let output = dir.path().join("out.zip");
    store
        .export_archive(
            &meta.id,
            &ExportOptions {
                output: output.clone(),
                include_blobs: false,
                include_global_log: false,
                password: None,
            },
        )
        .unwrap();
    let mut entries = zip_entries(&fs::read(&output).unwrap());
    let meta_bytes = entries.get_mut("meta.json").unwrap();
    let position = meta_bytes
        .windows(6)
        .position(|window| window == b"Tamper")
        .expect("meta title present");
    meta_bytes[position..position + 6].copy_from_slice(b"Tamp3r");
    let tampered = rewrite_zip(&entries);
    let error = store
        .import_archive_bytes(
            &tampered,
            &ImportOptions {
                force: true,
                password: None,
            },
        )
        .unwrap_err();
    assert!(
        matches!(error, SessionTransferError::HashMismatch { ref path, .. } if path == "meta.json"),
        "{error:?}"
    );
    // Debug archives are not importable.
    let debug_result = omnicode_session::export_debug_zip(
        &store,
        &meta.id,
        &ExportOptions {
            output: dir.path().join("debug.zip"),
            include_blobs: false,
            include_global_log: false,
            password: None,
        },
    )
    .unwrap();
    assert_eq!(debug_result.manifest.kind, ARCHIVE_KIND_DEBUG);
    let error = store
        .import_archive(
            &dir.path().join("debug.zip"),
            &ImportOptions {
                force: true,
                password: None,
            },
        )
        .unwrap_err();
    assert!(matches!(error, SessionTransferError::Unsupported(_)));
}

#[test]
fn debug_zip_redacts_config_logs_and_env_summary() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(home.join("logs")).unwrap();
    fs::write(
        home.join("config.toml"),
        r#"
[model]
provider = "local"
model = "local/sk-debug-secret-123"

[providers.local]
base_url = "https://main.example.invalid/v1"
auth = "bearer"
api_key_env = "OPENAI_API_KEY"

[[hooks]]
event = "UserPromptSubmit"
command = "curl -H 'authorization: bearer hook-secret-999'"

[hooks.env]
API_TOKEN = "super-secret-value"
"#,
    )
    .unwrap();
    fs::write(
        home.join("logs/omnicode.log"),
        "global authorization: bearer global-secret-456\n",
    )
    .unwrap();
    let store = SessionStore::open(&home).unwrap();
    let meta = store.create("Debug").unwrap();
    let sid_dir = home.join("sessions").join(&meta.id);
    fs::create_dir_all(sid_dir.join("logs")).unwrap();
    fs::write(
        sid_dir.join("logs/omnicode.log"),
        "session api_key=sk-session-secret-789\n",
    )
    .unwrap();
    unsafe { std::env::set_var("OMNICODE_TEST_TOKEN", "env-secret-value") };
    let output = dir.path().join("debug.zip");
    omnicode_session::export_debug_zip(
        &store,
        &meta.id,
        &ExportOptions {
            output: output.clone(),
            include_blobs: false,
            include_global_log: true,
            password: None,
        },
    )
    .unwrap();
    unsafe { std::env::remove_var("OMNICODE_TEST_TOKEN") };
    let entries = zip_entries(&fs::read(&output).unwrap());
    let config = String::from_utf8(entries["debug/config.toml"].clone()).unwrap();
    assert!(config.contains("<redacted>"), "{config}");
    for secret in [
        "sk-debug-secret-123",
        "hook-secret-999",
        "super-secret-value",
    ] {
        assert!(
            !config.contains(secret),
            "{secret} leaked in config:\n{config}"
        );
    }
    let env = String::from_utf8(entries["debug/environment.json"].clone()).unwrap();
    assert!(!env.contains("env-secret-value"), "{env}");
    assert!(env.contains("OMNICODE_TEST_TOKEN"));
    let global = String::from_utf8(entries["debug/logs/global.log"].clone()).unwrap();
    assert!(!global.contains("global-secret-456"), "{global}");
    assert!(global.contains("[redacted]"));
    let session = String::from_utf8(entries["debug/logs/session.log"].clone()).unwrap();
    assert!(!session.contains("sk-session-secret-789"), "{session}");
    assert!(session.contains("[redacted]"));
    assert!(!entries.contains_key("logs/global/omnicode.log"));
}
