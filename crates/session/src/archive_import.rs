//! Session ZIP import: envelope decryption, manifest hash verification,
//! path classification, wire-chain validation, atomic stage/swap and index
//! refresh (spec 0023d).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use omnicode_protocol::{EventRecord, SessionId, SessionMeta};
use serde_json::Value;
use zip::ZipArchive;

use crate::archive::{ImportOptions, ImportResult, unique_suffix};
use crate::archive_format::{
    ARCHIVE_KIND_SESSION, ArchiveManifest, ArchivePath, classify_archive_path,
    is_import_authorization_event, reseal_wire_bytes, validate_wire_bytes,
};
use crate::crypto;
use crate::transfer_error::{ImportConflictError, SessionTransferError, TransferResult};
use crate::{MAIN_AGENT, SessionStore};

/// Import safety caps (zip-bomb and unbounded-buffering guards).
pub const MAX_ARCHIVE_ENTRIES: usize = 4096;
pub const MAX_ARCHIVE_ENTRY_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_ARCHIVE_TOTAL_BYTES: u64 = 256 * 1024 * 1024;

impl SessionStore {
    /// Import a session archive from a path.
    pub fn import_archive(
        &self,
        path: &Path,
        options: &ImportOptions,
    ) -> TransferResult<ImportResult> {
        let bytes = fs::read(path)?;
        self.import_archive_bytes(&bytes, options)
    }

    /// Import a session archive from raw bytes (plain ZIP or encrypted envelope).
    pub fn import_archive_bytes(
        &self,
        raw: &[u8],
        options: &ImportOptions,
    ) -> TransferResult<ImportResult> {
        let zip_bytes = if crypto::is_encrypted(raw) {
            let password = options
                .password
                .as_deref()
                .ok_or(SessionTransferError::PasswordRequired)?;
            crypto::decrypt(raw, password)?
        } else {
            raw.to_vec()
        };
        if zip_bytes.len() as u64 > MAX_ARCHIVE_TOTAL_BYTES {
            return Err(SessionTransferError::InvalidArchive(format!(
                "archive exceeds {MAX_ARCHIVE_TOTAL_BYTES} bytes"
            )));
        }
        let mut zip = ZipArchive::new(Cursor::new(&zip_bytes))
            .map_err(|error| SessionTransferError::Zip(error.to_string()))?;
        if zip.len() > MAX_ARCHIVE_ENTRIES {
            return Err(SessionTransferError::InvalidArchive(format!(
                "archive has too many entries ({})",
                zip.len()
            )));
        }
        let mut files: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut total_bytes: u64 = 0;
        for index in 0..zip.len() {
            let mut member = zip
                .by_index(index)
                .map_err(|error| SessionTransferError::Zip(error.to_string()))?;
            if member.is_dir() {
                continue;
            }
            let name = member.name().to_string();
            if !crate::archive_format::safe_archive_path(&name) {
                return Err(SessionTransferError::InvalidArchive(format!(
                    "unsafe archive path '{name}'"
                )));
            }
            if files.contains_key(&name) {
                return Err(SessionTransferError::InvalidArchive(format!(
                    "duplicate archive entry '{name}'"
                )));
            }
            if member.size() > MAX_ARCHIVE_ENTRY_BYTES {
                return Err(SessionTransferError::InvalidArchive(format!(
                    "archive entry '{name}' exceeds {MAX_ARCHIVE_ENTRY_BYTES} bytes"
                )));
            }
            let mut bytes = Vec::new();
            (&mut member)
                .take(MAX_ARCHIVE_ENTRY_BYTES + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() as u64 > MAX_ARCHIVE_ENTRY_BYTES {
                return Err(SessionTransferError::InvalidArchive(format!(
                    "archive entry '{name}' exceeds {MAX_ARCHIVE_ENTRY_BYTES} bytes"
                )));
            }
            total_bytes = total_bytes.saturating_add(bytes.len() as u64);
            if total_bytes > MAX_ARCHIVE_TOTAL_BYTES {
                return Err(SessionTransferError::InvalidArchive(format!(
                    "archive expands beyond {MAX_ARCHIVE_TOTAL_BYTES} bytes"
                )));
            }
            files.insert(name, bytes);
        }
        let manifest_bytes = files
            .remove("manifest.json")
            .ok_or_else(|| SessionTransferError::InvalidArchive("missing manifest.json".into()))?;
        let manifest: ArchiveManifest = serde_json::from_slice(&manifest_bytes)?;
        verify_manifest(&manifest, &files)?;

        let meta_bytes = files
            .get("meta.json")
            .ok_or_else(|| SessionTransferError::InvalidArchive("missing meta.json".into()))?;
        let meta: SessionMeta = serde_json::from_slice(meta_bytes)?;
        let _sid = SessionId::parse(&meta.id)?;
        if manifest.session_id != meta.id {
            return Err(SessionTransferError::InvalidArchive(
                "manifest session_id does not match meta.json".into(),
            ));
        }
        if let Some(state) = files.get("state.json") {
            let _: Value = serde_json::from_slice(state)?;
        }

        let mut wires: Vec<(String, Vec<u8>, Vec<EventRecord>)> = Vec::new();
        let mut blob_entries: Vec<(String, &Vec<u8>)> = Vec::new();
        let mut history: Option<&Vec<u8>> = None;
        for (path, bytes) in &files {
            match classify_archive_path(path) {
                ArchivePath::Wire { agent } => {
                    let mut records = validate_wire_bytes(bytes, &meta.id, &agent)?;
                    // Drop forged permission/approval/swarm/compaction state so
                    // an imported session cannot change local enforcement.
                    records.retain(|record| {
                        !is_import_authorization_event(&record.kind, &record.payload)
                    });
                    let sealed = reseal_wire_bytes(&records)?;
                    wires.push((agent, sealed, records));
                }
                ArchivePath::Blob { hash } => {
                    let actual = crate::archive_format::blake3_hex(bytes);
                    if actual != hash {
                        return Err(SessionTransferError::HashMismatch {
                            path: path.clone(),
                            expected: hash,
                            actual,
                        });
                    }
                    blob_entries.push((hash, bytes));
                }
                ArchivePath::History => {
                    history = Some(bytes);
                }
                ArchivePath::Meta
                | ArchivePath::State
                | ArchivePath::Plan
                | ArchivePath::IgnoreLog => {}
                ArchivePath::Debug | ArchivePath::Disallowed => {
                    return Err(SessionTransferError::InvalidArchive(format!(
                        "entry not allowed in a session archive: {path}"
                    )));
                }
            }
        }
        if let Some(bytes) = history {
            validate_history(bytes)?;
        }
        if !wires.iter().any(|(agent, _, _)| agent == MAIN_AGENT) {
            return Err(SessionTransferError::InvalidArchive(
                "missing agents/main/wire.jsonl".into(),
            ));
        }
        let sessions_dir = self.home().join("sessions");
        let final_dir = sessions_dir.join(&meta.id);
        let exists = self.index().get_session(&meta.id)?.is_some() || final_dir.exists();
        if exists && !options.force {
            return Err(ImportConflictError::session_id(&meta.id).into());
        }
        let mut blobs = 0usize;
        for (_, bytes) in &blob_entries {
            self.blobs().put(bytes)?;
            blobs += 1;
        }
        fs::create_dir_all(&sessions_dir)?;
        let unique = unique_suffix();
        let stage = sessions_dir.join(format!(".import-{}-{unique}", meta.id));
        let staged = write_stage(&stage, meta_bytes, &wires, &files);
        if let Err(error) = staged {
            let _ = fs::remove_dir_all(&stage);
            return Err(error);
        }
        let mut backup: Option<PathBuf> = None;
        if final_dir.exists() {
            let bak = sessions_dir.join(format!(".backup-{}-{unique}", meta.id));
            fs::rename(&final_dir, &bak)?;
            backup = Some(bak);
        }
        if let Err(error) = fs::rename(&stage, &final_dir) {
            let _ = fs::remove_dir_all(&stage);
            if let Some(bak) = backup {
                let _ = fs::rename(&bak, &final_dir);
            }
            return Err(error.into());
        }
        if let Some(bak) = backup {
            let _ = fs::remove_dir_all(bak);
        }
        self.index().delete_session(&meta.id)?;
        self.index().upsert_session(&meta)?;
        let mut events = 0usize;
        for (_, _, records) in &wires {
            for record in records {
                self.index().insert_event(record)?;
                events += 1;
            }
        }
        Ok(ImportResult {
            meta,
            entries: files.len() + 1,
            blobs,
            events,
        })
    }
}

/// Validate imported `history/turns.jsonl`: every line must be a JSON object
/// and every file hash must be a valid 64-char lowercase hex digest (or null).
fn validate_history(bytes: &[u8]) -> TransferResult<()> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| SessionTransferError::InvalidArchive("history is not UTF-8".into()))?;
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(line).map_err(|error| {
            SessionTransferError::InvalidArchive(format!(
                "history line {} is not valid JSON: {error}",
                index + 1
            ))
        })?;
        let Some(files) = value.get("files").and_then(Value::as_array) else {
            continue;
        };
        for file in files {
            match file.get("path").and_then(Value::as_str) {
                Some(path) if !path.is_empty() && !path.contains('\0') => {}
                _ => {
                    return Err(SessionTransferError::InvalidArchive(format!(
                        "history line {} has an invalid file path",
                        index + 1
                    )));
                }
            }
            for field in ["before_hash", "after_hash"] {
                match file.get(field) {
                    None | Some(Value::Null) => {}
                    Some(Value::String(hash)) if crate::archive_format::is_hex_hash(hash) => {}
                    _ => {
                        return Err(SessionTransferError::InvalidArchive(format!(
                            "history line {} has an invalid {field}",
                            index + 1
                        )));
                    }
                }
            }
        }
    }
    Ok(())
}

fn verify_manifest(
    manifest: &ArchiveManifest,
    files: &BTreeMap<String, Vec<u8>>,
) -> TransferResult<()> {
    if manifest.format != crate::archive_format::ARCHIVE_FORMAT {
        return Err(SessionTransferError::Unsupported(format!(
            "unsupported archive format '{}'",
            manifest.format
        )));
    }
    if manifest.kind != ARCHIVE_KIND_SESSION {
        return Err(SessionTransferError::Unsupported(format!(
            "cannot import a '{}' archive as a session; debug archives are diagnostics only",
            manifest.kind
        )));
    }
    let mut listed: BTreeSet<&str> = BTreeSet::new();
    for entry in &manifest.entries {
        if !listed.insert(entry.path.as_str()) {
            return Err(SessionTransferError::InvalidArchive(format!(
                "duplicate manifest entry '{}'",
                entry.path
            )));
        }
        let bytes = files.get(&entry.path).ok_or_else(|| {
            SessionTransferError::InvalidArchive(format!("missing entry '{}'", entry.path))
        })?;
        if bytes.len() as u64 != entry.bytes {
            return Err(SessionTransferError::InvalidArchive(format!(
                "entry '{}' size mismatch (manifest {}, actual {})",
                entry.path,
                entry.bytes,
                bytes.len()
            )));
        }
        let actual = crate::archive_format::blake3_hex(bytes);
        if actual != entry.blake3 {
            return Err(SessionTransferError::HashMismatch {
                path: entry.path.clone(),
                expected: entry.blake3.clone(),
                actual,
            });
        }
    }
    if let Some(extra) = files.keys().find(|path| !listed.contains(path.as_str())) {
        return Err(SessionTransferError::InvalidArchive(format!(
            "archive contains unlisted entry '{extra}'"
        )));
    }
    Ok(())
}

fn write_stage(
    stage: &Path,
    meta_bytes: &[u8],
    wires: &[(String, Vec<u8>, Vec<EventRecord>)],
    files: &BTreeMap<String, Vec<u8>>,
) -> TransferResult<()> {
    fs::create_dir_all(stage)?;
    fs::write(stage.join("session.json"), meta_bytes)?;
    for (agent, bytes, _) in wires {
        let path = stage.join("agents").join(agent).join("wire.jsonl");
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, bytes)?;
    }
    for (path, bytes) in files {
        if matches!(
            classify_archive_path(path),
            ArchivePath::Plan | ArchivePath::History
        ) {
            let dest = stage.join(path);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent)?;
            }
            fs::write(dest, bytes)?;
        }
    }
    Ok(())
}
