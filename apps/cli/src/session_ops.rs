//! Top-level session alias commands (spec 0027a): `fork`, `export`, `import`,
//! `apply` and `import-apply`, delegating to the same store/archive/transfer
//! code as the `session` subcommands.

use std::io::Read;
use std::path::{Path, PathBuf};

use omnicode_sdk::SessionStore;

use crate::{print_json, session_archive};

/// Format tag of portable session transfer documents.
const TRANSFER_FORMAT: &str = "omnicode.session.transfer/1";

pub struct ExportArgs {
    pub debug: bool,
    pub output: Option<PathBuf>,
    pub yes: bool,
    pub include_blobs: bool,
    pub no_include_global_log: bool,
    pub encrypt: bool,
}

fn is_zip(path: &Path) -> Result<bool, String> {
    let mut handle = std::fs::File::open(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let mut magic = [0u8; 2];
    let read = handle
        .read(&mut magic)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    Ok(read >= 2 && &magic == b"PK")
}

pub fn fork(store: &SessionStore, id: &str, at: Option<u64>) -> Result<(), String> {
    let meta = store.fork(id, at).map_err(|error| error.to_string())?;
    print_json(&meta)
}

pub fn export(store: &SessionStore, id: &str, args: ExportArgs) -> Result<(), String> {
    let prefix = if args.debug {
        "omnicode-debug"
    } else {
        "omnicode-export"
    };
    let path = args
        .output
        .clone()
        .unwrap_or_else(|| PathBuf::from(session_archive::default_output(prefix, id, "zip")));
    if path.exists() && !args.yes {
        return Err(format!(
            "output file already exists: {} (pass -y/--yes to overwrite)",
            path.display()
        ));
    }
    if args.debug {
        session_archive::export_debug(store, id, Some(&path), !args.no_include_global_log)
    } else {
        session_archive::export_zip(
            store,
            id,
            Some(&path),
            args.include_blobs,
            !args.no_include_global_log,
            args.encrypt,
        )
    }
}

pub fn import(store: &SessionStore, file: &Path, force: bool) -> Result<(), String> {
    if is_zip(file)? {
        return session_archive::import_zip(store, file, force);
    }
    let text = std::fs::read_to_string(file)
        .map_err(|error| format!("cannot read {}: {error}", file.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|error| format!("invalid JSON in {}: {error}", file.display()))?;
    if value.get("format").and_then(serde_json::Value::as_str) == Some(TRANSFER_FORMAT) {
        return session_archive::transfer_import(store, file, None, false, force);
    }
    let meta = store.import(&value).map_err(|error| error.to_string())?;
    print_json(&meta)
}

pub fn apply(
    store: &SessionStore,
    file: &Path,
    target: Option<&str>,
    force: bool,
) -> Result<(), String> {
    if is_zip(file)? {
        return Err(format!(
            "`apply` expects a transfer document (JSON), got a ZIP archive: {}",
            file.display()
        ));
    }
    session_archive::transfer_import(store, file, target, true, force)
}

pub fn import_apply(
    store: &SessionStore,
    file: &Path,
    target: Option<&str>,
    force: bool,
) -> Result<(), String> {
    if is_zip(file)? {
        if target.is_some() {
            return Err(
                "`import-apply --target` applies to transfer documents; ZIP archives import as a new session"
                    .into(),
            );
        }
        return session_archive::import_zip(store, file, force);
    }
    session_archive::transfer_import(store, file, target, true, force)
}
