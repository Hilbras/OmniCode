//! `skills-lock.json`: record provenance + content hash for installed skills,
//! and verify a catalog against the lock.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::Catalog;
use crate::Result;
use crate::types::Skill;

/// Lock file format v1.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LockFile {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub skills: Vec<LockEntry>,
}

fn default_version() -> u32 {
    1
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LockEntry {
    pub name: String,
    pub source: String,
    /// Path relative to the workspace root (informational).
    pub origin: String,
    /// BLAKE3 hex of `SKILL.md` bytes at lock time.
    pub hash: String,
}

/// A lock mismatch: new, removed, or changed skills.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mismatch {
    Missing(String),
    Changed {
        name: String,
        expected: String,
        actual: String,
    },
    Added(String),
}

impl LockFile {
    /// Build a lock from the current catalog.
    pub fn from_catalog(catalog: &Catalog) -> Result<Self> {
        let mut skills = Vec::new();
        for s in catalog.list() {
            skills.push(LockEntry {
                name: s.name.clone(),
                source: format!("{:?}", s.source).to_lowercase(),
                origin: s.path.display().to_string(),
                hash: hash_skill(s)?,
            });
        }
        skills.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(Self { version: 1, skills })
    }

    /// Read a lock from JSON; missing file → empty lock.
    pub fn read(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&text)?)
    }

    /// Write pretty JSON.
    pub fn write(&self, path: &Path) -> Result<()> {
        std::fs::write(path, serde_json::to_vec_pretty(self)?)?;
        Ok(())
    }

    /// Compare the lock to the current catalog.
    pub fn verify(&self, catalog: &Catalog) -> Result<Vec<Mismatch>> {
        let mut out = Vec::new();
        let current: Vec<&Skill> = catalog.list().iter().collect();
        for entry in &self.skills {
            match catalog.get(&entry.name) {
                None => out.push(Mismatch::Missing(entry.name.clone())),
                Some(s) => {
                    let actual = hash_skill(s)?;
                    if actual != entry.hash {
                        out.push(Mismatch::Changed {
                            name: entry.name.clone(),
                            expected: entry.hash.clone(),
                            actual,
                        });
                    }
                }
            }
        }
        for s in &current {
            if !self.skills.iter().any(|e| e.name == s.name) {
                out.push(Mismatch::Added(s.name.clone()));
            }
        }
        Ok(out)
    }
}

/// BLAKE3 hex of the SKILL.md file's current contents (falls back to body).
pub fn hash_skill(s: &Skill) -> Result<String> {
    let bytes = match std::fs::read(&s.path) {
        Ok(b) => b,
        Err(_) => s.body.as_bytes().to_vec(),
    };
    Ok(blake3::hash(&bytes).to_hex().to_string())
}
