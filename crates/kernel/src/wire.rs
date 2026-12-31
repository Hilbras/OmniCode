//! Append-only `wire.jsonl` reader/writer with repair-to-valid-prefix.

use std::fs::{self, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

use omnicode_protocol::EventRecord;

use crate::chain;
use crate::{KernelError, Result, now_ms};

/// Handle to one agent's wire log file.
#[derive(Debug, Clone)]
pub struct WireLog {
    path: PathBuf,
}

/// Result of reading a wire log.
#[derive(Debug)]
pub struct WireScan {
    pub records: Vec<EventRecord>,
    /// Number of trailing lines ignored because they are corrupt/torn.
    pub dropped_tail: usize,
    /// Byte length of the valid prefix (write offset for repair).
    pub valid_bytes: u64,
}

impl WireLog {
    /// Open (or lazily create on append) the log at `path`.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Append one event with the next seq + chain hash. Creates the file if missing.
    pub fn append(&self, mut record: EventRecord) -> Result<EventRecord> {
        let scan = if self.path.exists() {
            self.scan()?
        } else {
            WireScan {
                records: Vec::new(),
                dropped_tail: 0,
                valid_bytes: 0,
            }
        };
        let (seq, prev) = match scan.records.last() {
            Some(last) => (last.seq + 1, last.hash.clone()),
            None => (1, String::new()),
        };
        chain::seal(&mut record, seq, &prev);
        let line = serde_json::to_vec(&record)?;
        if scan.valid_bytes > 0 || self.path.exists() {
            let len = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
            if len > scan.valid_bytes {
                self.repair_to(scan.valid_bytes)?;
            }
        }
        if let Some(parent) = self.path.parent() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                std::fs::DirBuilder::new()
                    .recursive(true)
                    .mode(0o700)
                    .create(parent)?;
            }
            #[cfg(not(unix))]
            {
                fs::create_dir_all(parent)?;
            }
        }
        let mut options = OpenOptions::new();
        options.create(true).append(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&self.path)?;
        file.write_all(&line)?;
        file.write_all(b"\n")?;
        file.sync_data()?;
        Ok(record)
    }

    /// Read all valid records, stopping at the first broken link/corrupt line.
    pub fn scan(&self) -> Result<WireScan> {
        let file = fs::File::open(&self.path)?;
        let mut reader = BufReader::new(file);
        let mut records: Vec<EventRecord> = Vec::new();
        let mut valid_bytes: u64 = 0;
        let mut dropped_tail = 0usize;
        let mut buf: Vec<u8> = Vec::new();
        loop {
            buf.clear();
            let read = reader.read_until(b'\n', &mut buf)?;
            if read == 0 {
                break;
            }
            // A valid record line ends with '\n'. A torn final line without a
            // newline is dropped so the next append cannot concatenate lines.
            if !buf.ends_with(b"\n") {
                dropped_tail += 1;
                break;
            }
            let mut body = &buf[..buf.len() - 1];
            if body.ends_with(b"\r") {
                body = &body[..body.len() - 1];
            }
            let Ok(line) = std::str::from_utf8(body) else {
                dropped_tail += 1;
                break;
            };
            if line.trim().is_empty() {
                break;
            }
            let parsed: std::result::Result<EventRecord, _> = serde_json::from_str(line);
            let record = match parsed {
                Ok(r) => r,
                Err(_) => {
                    dropped_tail += 1;
                    break;
                }
            };
            let (expect_seq, expect_prev) = match records.last() {
                Some(last) => (last.seq + 1, last.hash.as_str()),
                None => (1, ""),
            };
            if !chain::links(&record, expect_seq, expect_prev) {
                dropped_tail += 1;
                break;
            }
            valid_bytes += read as u64;
            records.push(record);
        }
        Ok(WireScan {
            records,
            dropped_tail,
            valid_bytes,
        })
    }

    /// Truncate the file to `valid_bytes`, keeping a `.bak` copy if anything is lost.
    pub fn repair_to(&self, valid_bytes: u64) -> Result<()> {
        let len = fs::metadata(&self.path).map(|m| m.len()).unwrap_or(0);
        if len <= valid_bytes {
            return Ok(());
        }
        let backup = self.path.with_extension(format!("jsonl.bak-{}", now_ms()));
        fs::copy(&self.path, &backup)?;
        let file = OpenOptions::new().write(true).open(&self.path)?;
        file.set_len(valid_bytes)?;
        file.sync_all()?;
        tracing::warn!(path = %self.path.display(), backup = %backup.display(), "repaired wire log to valid prefix");
        Ok(())
    }

    /// Delete the file if it is empty.
    pub fn remove_if_empty(&self) -> Result<()> {
        if fs::metadata(&self.path)
            .map(|m| m.len() == 0)
            .unwrap_or(false)
        {
            fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

/// Convenience: read the valid records of `path` (empty if the file is missing).
pub fn read_records(path: &Path) -> Result<Vec<EventRecord>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    Ok(WireLog::new(path).scan()?.records)
}

/// Build an error for a corrupt tail when strict reading is requested.
pub fn corrupt_error(scan: &WireScan) -> Option<KernelError> {
    (scan.dropped_tail > 0).then(|| KernelError::CorruptWire {
        line: scan.records.len() + 1,
        reason: format!("{} trailing line(s) dropped", scan.dropped_tail),
    })
}
