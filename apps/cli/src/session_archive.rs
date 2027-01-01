//! CLI session archive/transfer/revert commands (spec 0023d).

use std::path::Path;

use omnicode_sdk::{ExportOptions, ImportOptions, SessionStore, read_transfer};
use omnicode_sdk::{Harness, HarnessOptions};

pub(crate) fn default_output(prefix: &str, id: &str, ext: &str) -> String {
    let short: String = id.chars().take(8).collect();
    format!("{prefix}-{short}-{}.{ext}", omnicode_kernel::now_ms())
}

fn env_password() -> Option<String> {
    std::env::var("OMNICODE_EXPORT_PASSWORD")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn print_json<T: serde::Serialize>(value: &T) -> Result<(), String> {
    println!(
        "{}",
        serde_json::to_string_pretty(value).map_err(|error| error.to_string())?
    );
    Ok(())
}

pub fn export_zip(
    store: &SessionStore,
    id: &str,
    output: Option<&Path>,
    include_blobs: bool,
    include_global_log: bool,
    encrypt: bool,
) -> Result<(), String> {
    let password = if encrypt {
        Some(env_password().ok_or_else(|| {
            "encrypted export requires OMNICODE_EXPORT_PASSWORD to be set".to_string()
        })?)
    } else {
        None
    };
    let path = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| Path::new(&default_output("omnicode-export", id, "zip")).to_path_buf());
    let options = ExportOptions {
        output: path,
        include_blobs,
        include_global_log,
        password,
    };
    let result = store
        .export_archive(id, &options)
        .map_err(|error| error.to_string())?;
    println!("{}", result.path.display());
    Ok(())
}

pub fn export_debug(
    store: &SessionStore,
    id: &str,
    output: Option<&Path>,
    include_global_log: bool,
) -> Result<(), String> {
    let path = output
        .map(Path::to_path_buf)
        .unwrap_or_else(|| Path::new(&default_output("omnicode-debug", id, "zip")).to_path_buf());
    let options = ExportOptions {
        output: path,
        include_blobs: true,
        include_global_log,
        password: None,
    };
    let result =
        omnicode_sdk::export_debug_zip(store, id, &options).map_err(|error| error.to_string())?;
    println!("{}", result.path.display());
    Ok(())
}

pub fn import_zip(store: &SessionStore, file: &Path, force: bool) -> Result<(), String> {
    let options = ImportOptions {
        force,
        password: env_password(),
    };
    let result = store
        .import_archive(file, &options)
        .map_err(|error| error.to_string())?;
    print_json(&serde_json::json!({
        "session_id": result.meta.id,
        "title": result.meta.title,
        "entries": result.entries,
        "blobs": result.blobs,
        "events": result.events,
    }))
}

pub fn transfer_export(
    store: &SessionStore,
    id: &str,
    output: Option<&Path>,
    sanitize: bool,
) -> Result<(), String> {
    let transfer = store
        .export_transfer(id, sanitize)
        .map_err(|error| error.to_string())?;
    let text = serde_json::to_string_pretty(&transfer).map_err(|error| error.to_string())?;
    if let Some(path) = output {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(path, format!("{text}\n")).map_err(|error| error.to_string())?;
        println!("{}", path.display());
    } else {
        println!("{text}");
    }
    Ok(())
}

pub fn transfer_import(
    store: &SessionStore,
    file: &Path,
    target: Option<&str>,
    apply: bool,
    force: bool,
) -> Result<(), String> {
    let transfer = read_transfer(file).map_err(|error| error.to_string())?;
    if apply {
        let target_id = target.unwrap_or(&transfer.session.id);
        let report = store
            .apply_transfer(target_id, &transfer)
            .map_err(|error| error.to_string())?;
        print_json(&report)
    } else {
        let meta = store
            .import_transfer(&transfer, target, force)
            .map_err(|error| error.to_string())?;
        print_json(&meta)
    }
}

pub fn revert(
    home: &Path,
    cwd: &Path,
    id: &str,
    turn: Option<u64>,
    files: bool,
    force: bool,
) -> Result<(), String> {
    let trusted = omnicode_tui::trust_store::is_trusted(home, cwd);
    let harness = Harness::with_options(
        HarnessOptions::new(home)
            .with_cwd(cwd)
            .with_trusted(trusted),
    )
    .map_err(|error| error.message)?;
    let request = omnicode_sdk::RevertRequest { turn, files, force };
    let report = harness
        .revert_session(id, request)
        .map_err(|error| error.message)?;
    print_json(&report)
}
