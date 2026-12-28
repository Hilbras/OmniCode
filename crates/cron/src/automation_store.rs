//! Durable per-home automation store (`<home>/cron/automations.json`):
//! atomic writes, tolerant loads, deterministic `aut_<8hex>` ids.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::automation::Automation;
use crate::limits::{AUTOMATION_FILE, AUTOMATION_ID_PREFIX};
use crate::{CronError, CronResult};

pub const AUTOMATION_FILE_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AutomationFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub next_seq: u64,
    #[serde(default)]
    pub automations: Vec<Automation>,
}

fn default_version() -> u32 {
    AUTOMATION_FILE_VERSION
}

impl Default for AutomationFile {
    fn default() -> Self {
        Self {
            version: AUTOMATION_FILE_VERSION,
            next_seq: 0,
            automations: Vec::new(),
        }
    }
}

/// Deterministic `aut_` + 8 hex id from sequence + collision counter.
pub fn derive_automation_id(next_seq: u64, counter: u64) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"omnicode-automation:");
    hasher.update(next_seq.to_string().as_bytes());
    hasher.update(b":");
    hasher.update(counter.to_string().as_bytes());
    let hex = hasher.finalize().to_hex().to_string();
    format!("{AUTOMATION_ID_PREFIX}{}", &hex[..8])
}

#[derive(Debug, Clone)]
pub struct AutomationStore {
    path: PathBuf,
}

impl AutomationStore {
    pub fn new(home: &Path) -> Self {
        Self {
            path: home.join("cron").join(AUTOMATION_FILE),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Missing file is an empty document; unknown fields are ignored (serde
    /// default), malformed JSON is a typed error.
    pub fn load(&self) -> CronResult<AutomationFile> {
        let raw = match std::fs::read_to_string(&self.path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                return Ok(AutomationFile::default());
            }
            Err(err) => return Err(CronError::Io(err)),
        };
        let mut file: AutomationFile = serde_json::from_str(&raw)?;
        if file.version == 0 {
            file.version = AUTOMATION_FILE_VERSION;
        }
        Ok(file)
    }

    /// Atomic `automations.json.tmp` + rename write.
    pub fn save(&self, file: &AutomationFile) -> CronResult<()> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        let bytes = serde_json::to_vec_pretty(file)?;
        std::fs::write(&tmp, bytes)?;
        if let Err(err) = std::fs::rename(&tmp, &self.path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(CronError::Io(err));
        }
        Ok(())
    }

    pub fn list(&self) -> CronResult<Vec<Automation>> {
        Ok(self.load()?.automations)
    }

    pub fn get(&self, id: &str) -> CronResult<Option<Automation>> {
        Ok(self.load()?.automations.into_iter().find(|a| a.id == id))
    }

    pub fn upsert(&self, file: &mut AutomationFile, automation: Automation) -> CronResult<()> {
        if let Some(existing) = file.automations.iter_mut().find(|a| a.id == automation.id) {
            *existing = automation;
        } else {
            file.automations.push(automation);
        }
        self.save(file)
    }

    pub fn remove(&self, file: &mut AutomationFile, id: &str) -> CronResult<Option<Automation>> {
        let removed = file
            .automations
            .iter()
            .position(|a| a.id == id)
            .map(|idx| file.automations.remove(idx));
        if removed.is_some() {
            self.save(file)?;
        }
        Ok(removed)
    }
}
