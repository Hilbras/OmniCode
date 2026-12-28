//! Per-home leader lease (`<home>/cron/.leader.lease`) so only one host runs
//! automation triggers at a time (spec 0020d).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::limits::{LEADER_LEASE_REL, LEADER_LEASE_TTL_MS};
use crate::{CronError, CronResult};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaseRecord {
    pub owner: String,
    pub host: String,
    pub pid: u32,
    pub acquired_at: i64,
    pub expires_at: i64,
}

#[derive(Debug)]
pub struct LeaderLease {
    path: PathBuf,
    owner: String,
    expires_at: i64,
    keep_on_drop: bool,
}

impl LeaderLease {
    pub fn path(home: &Path) -> PathBuf {
        home.join(LEADER_LEASE_REL)
    }

    /// Read the current lease record (missing file = None).
    pub fn read(home: &Path) -> CronResult<Option<LeaseRecord>> {
        let path = Self::path(home);
        let raw = match std::fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(err) => return Err(CronError::Io(err)),
        };
        match serde_json::from_str::<LeaseRecord>(&raw) {
            Ok(record) => Ok(Some(record)),
            Err(_) => Ok(None),
        }
    }

    /// Acquire the lease, renewing when this owner already holds it. A live
    /// lease owned by another owner yields `LeaseHeld(owner)`; expired or
    /// corrupt leases are reclaimed atomically.
    pub fn acquire(home: &Path, owner: &str, now_ms: i64, ttl_ms: i64) -> CronResult<Self> {
        let ttl = if ttl_ms > 0 {
            ttl_ms
        } else {
            LEADER_LEASE_TTL_MS
        };
        let path = Self::path(home);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if let Some(existing) = Self::read(home)? {
            if existing.owner == owner {
                return Self::write_lease(&path, owner, now_ms, ttl, existing.acquired_at);
            }
            if existing.expires_at > now_ms {
                return Err(CronError::LeaseHeld(existing.owner));
            }
            let _ = std::fs::remove_file(&path);
        } else if path.exists() {
            // Corrupt lease file: reclaim it rather than blocking forever.
            let _ = std::fs::remove_file(&path);
        }
        let record = LeaseRecord {
            owner: owner.to_string(),
            host: hostname(),
            pid: std::process::id(),
            acquired_at: now_ms,
            expires_at: now_ms.saturating_add(ttl),
        };
        let bytes = serde_json::to_vec_pretty(&record)?;
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut file) => {
                use std::io::Write;
                let _ = file.write_all(&bytes);
                Ok(Self {
                    path,
                    owner: owner.to_string(),
                    expires_at: record.expires_at,
                    keep_on_drop: false,
                })
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                // Another host raced us between read and create.
                match Self::read(home)? {
                    Some(existing) => Err(CronError::LeaseHeld(existing.owner)),
                    None => Err(CronError::LeaseHeld("another host".into())),
                }
            }
            Err(err) => Err(CronError::Io(err)),
        }
    }

    fn write_lease(
        path: &Path,
        owner: &str,
        now_ms: i64,
        ttl_ms: i64,
        acquired_at: i64,
    ) -> CronResult<Self> {
        let record = LeaseRecord {
            owner: owner.to_string(),
            host: hostname(),
            pid: std::process::id(),
            acquired_at,
            expires_at: now_ms.saturating_add(ttl_ms),
        };
        let tmp = path.with_extension(format!("lease.tmp-{}", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec_pretty(&record)?)?;
        if let Err(err) = std::fs::rename(&tmp, path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(CronError::Io(err));
        }
        Ok(Self {
            path: path.to_path_buf(),
            owner: owner.to_string(),
            expires_at: record.expires_at,
            keep_on_drop: false,
        })
    }

    /// Extend this leader's lease from `now_ms`.
    pub fn renew(&mut self, now_ms: i64, ttl_ms: i64) -> CronResult<()> {
        let ttl = if ttl_ms > 0 {
            ttl_ms
        } else {
            LEADER_LEASE_TTL_MS
        };
        let existing = Self::read(
            self.path
                .parent()
                .and_then(|p| p.parent())
                .unwrap_or_else(|| Path::new(".")),
        )?
        .filter(|record| record.owner == self.owner);
        let acquired_at = existing.map(|r| r.acquired_at).unwrap_or(now_ms);
        let record = LeaseRecord {
            owner: self.owner.clone(),
            host: hostname(),
            pid: std::process::id(),
            acquired_at,
            expires_at: now_ms.saturating_add(ttl),
        };
        let tmp = self
            .path
            .with_extension(format!("lease.tmp-{}", std::process::id()));
        std::fs::write(&tmp, serde_json::to_vec_pretty(&record)?)?;
        std::fs::rename(&tmp, &self.path)?;
        self.expires_at = record.expires_at;
        Ok(())
    }

    pub fn owner(&self) -> &str {
        &self.owner
    }

    pub fn expires_at(&self) -> i64 {
        self.expires_at
    }

    /// Persist the lease after this object drops (service ticks renew it).
    pub fn keep(mut self) {
        self.keep_on_drop = true;
    }
}

impl Drop for LeaderLease {
    fn drop(&mut self) {
        if self.keep_on_drop {
            return;
        }
        if let Ok(Some(record)) = Self::read(
            self.path
                .parent()
                .and_then(|p| p.parent())
                .unwrap_or_else(|| Path::new(".")),
        ) && record.owner == self.owner
            && record.expires_at == self.expires_at
        {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn hostname() -> String {
    std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "local".into())
}
