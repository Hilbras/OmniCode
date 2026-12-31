//! Session ZIP export/import with hash manifest, optional history blobs,
//! global log and optional Argon2 + XChaCha20-Poly1305 encryption (spec 0023d).

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use omnicode_protocol::{AgentId, SessionId, SessionMeta};
use serde_json::Value;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::archive_format::{ARCHIVE_KIND_SESSION, ArchiveFile, ArchiveManifest, build_manifest};
use crate::crypto;
use crate::transfer_error::{SessionTransferError, TransferResult};
use crate::{MAIN_AGENT, SessionStore};

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

/// Options for ZIP export (regular and debug).
#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub output: PathBuf,
    pub include_blobs: bool,
    pub include_global_log: bool,
    pub password: Option<String>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            output: PathBuf::new(),
            include_blobs: false,
            include_global_log: true,
            password: None,
        }
    }
}

/// Result of a ZIP export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportResult {
    pub path: PathBuf,
    pub manifest: ArchiveManifest,
    pub encrypted: bool,
}

/// Options for ZIP import.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportOptions {
    pub force: bool,
    pub password: Option<String>,
}

/// Result of a ZIP import.
#[derive(Debug, Clone, PartialEq)]
pub struct ImportResult {
    pub meta: SessionMeta,
    pub entries: usize,
    pub blobs: usize,
    pub events: usize,
}

impl SessionStore {
    /// Export one session as a ZIP archive.
    pub fn export_archive(
        &self,
        session_id: &str,
        options: &ExportOptions,
    ) -> TransferResult<ExportResult> {
        write_session_archive(self, session_id, options, ARCHIVE_KIND_SESSION, Vec::new())
    }
}

pub(crate) fn write_session_archive(
    store: &SessionStore,
    session_id: &str,
    options: &ExportOptions,
    kind: &str,
    extra: Vec<ArchiveFile>,
) -> TransferResult<ExportResult> {
    let (meta, mut files) = collect_session_entries(store, session_id, options)?;
    files.extend(extra);
    write_entries(&meta, files, options, kind)
}

pub(crate) fn write_entries(
    meta: &SessionMeta,
    mut files: Vec<ArchiveFile>,
    options: &ExportOptions,
    kind: &str,
) -> TransferResult<ExportResult> {
    files.sort_by(|left, right| left.path.cmp(&right.path));
    let mut seen = BTreeSet::new();
    for file in &files {
        if !seen.insert(file.path.as_str()) {
            return Err(SessionTransferError::InvalidArchive(format!(
                "duplicate export entry '{}'",
                file.path
            )));
        }
    }
    let encrypted = options.password.is_some();
    let manifest = build_manifest(
        kind,
        &meta.id,
        &meta.title,
        &meta.work_dir,
        options.include_blobs,
        options.include_global_log,
        encrypted,
        &files,
    );
    let manifest_bytes = serde_json::to_vec_pretty(&manifest)?;
    write_zip_atomic(
        &options.output,
        &files,
        &manifest_bytes,
        options.password.as_deref(),
    )?;
    Ok(ExportResult {
        path: options.output.clone(),
        manifest,
        encrypted,
    })
}

pub(crate) fn collect_session_entries(
    store: &SessionStore,
    session_id: &str,
    options: &ExportOptions,
) -> TransferResult<(SessionMeta, Vec<ArchiveFile>)> {
    let meta = store
        .open_session(session_id)
        .map_err(|_| SessionTransferError::SessionNotFound(session_id.to_string()))?;
    let sid = SessionId::parse(session_id)?;
    let dir = store.session_dir(&sid);
    if !dir.is_dir() {
        return Err(SessionTransferError::SessionNotFound(
            session_id.to_string(),
        ));
    }
    let mut files = Vec::new();
    files.push(ArchiveFile::new(
        "meta.json",
        serde_json::to_vec_pretty(&meta)?,
    ));
    let state = store.replay(session_id, MAIN_AGENT, None)?;
    files.push(ArchiveFile::new(
        "state.json",
        serde_json::to_vec_pretty(&state)?,
    ));

    let agents_dir = dir.join("agents");
    let mut agents: Vec<String> = Vec::new();
    if agents_dir.is_dir() {
        for entry in fs::read_dir(&agents_dir)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                let name = entry.file_name().to_string_lossy().to_string();
                if AgentId::parse(&name).is_ok() {
                    agents.push(name);
                }
            }
        }
    }
    agents.sort();
    for agent in &agents {
        let wire = agents_dir.join(agent).join("wire.jsonl");
        if wire.is_file() {
            files.push(ArchiveFile::new(
                format!("agents/{agent}/wire.jsonl"),
                fs::read(&wire)?,
            ));
        }
        collect_tree(
            &agents_dir.join(agent).join("plans"),
            &format!("agents/{agent}/plans/"),
            &mut files,
        )?;
    }
    if !files
        .iter()
        .any(|file| file.path == "agents/main/wire.jsonl")
    {
        return Err(SessionTransferError::InvalidArchive(
            "session has no agents/main/wire.jsonl".into(),
        ));
    }
    collect_tree(&dir.join("plans"), "plans/", &mut files)?;

    let turns_path = dir.join("history").join("turns.jsonl");
    if turns_path.is_file() {
        let turns = fs::read(&turns_path)?;
        if options.include_blobs {
            for hash in history_blob_hashes(&turns)? {
                let blob = store.blobs().get(&hash).map_err(|error| {
                    SessionTransferError::InvalidArchive(format!(
                        "history blob {hash} is missing from the CAS: {error}"
                    ))
                })?;
                files.push(ArchiveFile::new(format!("blobs/{hash}"), blob));
            }
        }
        files.push(ArchiveFile::new("history/turns.jsonl", turns));
    }
    let session_log = dir.join("logs").join("omnicode.log");
    if session_log.is_file() {
        files.push(ArchiveFile::new(
            "logs/session/omnicode.log",
            fs::read(session_log)?,
        ));
    }
    if options.include_global_log {
        let global_log = store.home().join("logs").join("omnicode.log");
        if global_log.is_file() {
            files.push(ArchiveFile::new(
                "logs/global/omnicode.log",
                fs::read(global_log)?,
            ));
        }
    }
    files.sort_by(|left, right| left.path.cmp(&right.path));
    Ok((meta, files))
}

fn collect_tree(root: &Path, prefix: &str, out: &mut Vec<ArchiveFile>) -> TransferResult<()> {
    if !root.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<fs::DirEntry> =
        fs::read_dir(root)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let file_type = entry.file_type()?;
        let name = entry.file_name().to_string_lossy().to_string();
        if file_type.is_dir() {
            collect_tree(&entry.path(), &format!("{prefix}{name}/"), out)?;
        } else if file_type.is_file() {
            out.push(ArchiveFile::new(
                format!("{prefix}{name}"),
                fs::read(entry.path())?,
            ));
        }
    }
    Ok(())
}

fn history_blob_hashes(turns: &[u8]) -> TransferResult<Vec<String>> {
    let text = std::str::from_utf8(turns).map_err(|_| {
        SessionTransferError::InvalidArchive("history turns.jsonl is not UTF-8".into())
    })?;
    let mut hashes = BTreeSet::new();
    for line in text.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let value: Value = serde_json::from_str(line)?;
        if let Some(files) = value.get("files").and_then(Value::as_array) {
            for file in files {
                for key in ["before_hash", "after_hash"] {
                    if let Some(hash) = file.get(key).and_then(Value::as_str) {
                        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                            return Err(SessionTransferError::InvalidArchive(format!(
                                "invalid blob hash '{hash}' in history records"
                            )));
                        }
                        hashes.insert(hash.to_string());
                    }
                }
            }
        }
    }
    Ok(hashes.into_iter().collect())
}

fn write_zip_atomic(
    output: &Path,
    files: &[ArchiveFile],
    manifest_bytes: &[u8],
    password: Option<&str>,
) -> TransferResult<()> {
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let temp = temp_path(output);
    let write = (|| -> TransferResult<()> {
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let zip_file = options.open(&temp)?;
        let mut zip = ZipWriter::new(std::io::BufWriter::new(zip_file));
        let file_options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o600);
        for file in files {
            zip.start_file(file.path.as_str(), file_options)?;
            zip.write_all(&file.bytes)?;
        }
        zip.start_file("manifest.json", file_options)?;
        zip.write_all(manifest_bytes)?;
        zip.finish()?;
        if let Some(password) = password {
            let zip_bytes = fs::read(&temp)?;
            let encrypted = crypto::encrypt(&zip_bytes, password)?;
            fs::write(&temp, encrypted)?;
        }
        fs::rename(&temp, output)?;
        Ok(())
    })();
    if write.is_err() {
        let _ = fs::remove_file(&temp);
    }
    write
}

fn temp_path(output: &Path) -> PathBuf {
    let parent = output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = output
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("archive");
    parent.join(format!(".{name}.tmp-{}", unique_suffix()))
}

pub(crate) fn unique_suffix() -> String {
    let counter = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("{}-{nanos}-{counter}", std::process::id())
}
