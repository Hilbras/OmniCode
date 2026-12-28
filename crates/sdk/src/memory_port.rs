//! Session-bound `MemoryPort` adapter helpers (spec 0022c).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use omnicode_config::Config;
use omnicode_memory::{MemoryRecord, MemoryStore};
use omnicode_tools::memory_port::{MemoryEvidenceView, MemoryPort, MemoryRecordView};
use serde_json::Value;

use crate::memory_control::scope_view_for;
use crate::memory_runtime::{MemoryRuntimeSettings, emit_memory_updated, settings_for};
use crate::session::SessionHandle;

pub(crate) struct SessionMemoryPort {
    pub(crate) handle: SessionHandle,
    pub(crate) settings: MemoryRuntimeSettings,
    pub(crate) cwd: PathBuf,
}

/// Build a memory port bound to one session (caller checks enabled).
pub(crate) fn memory_port(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
) -> Arc<dyn MemoryPort> {
    Arc::new(SessionMemoryPort {
        handle: handle.clone(),
        settings: settings_for(config, handle.home()),
        cwd: cwd.to_path_buf(),
    })
}

/// Build the memory port only when the feature is enabled.
pub(crate) fn memory_port_if_enabled(
    handle: &SessionHandle,
    config: &Config,
    cwd: &Path,
) -> Option<Arc<dyn MemoryPort>> {
    settings_for(config, handle.home())
        .enabled
        .then(|| memory_port(handle, config, cwd))
}

pub(crate) fn record_view(record: &MemoryRecord) -> MemoryRecordView {
    MemoryRecordView {
        id: record.id.clone(),
        content: record.content.clone(),
        scope: record.scope.tier().to_string(),
        scope_key: record.scope_key.clone(),
        trust: record.trust.as_str().to_string(),
        sensitivity: record.sensitivity.as_str().to_string(),
        status: record.status.as_str().to_string(),
        provenance: record.provenance.as_str().to_string(),
        stale: record.stale,
        legal_hold: record.legal_hold,
        tags: record.tags.clone(),
        evidence: record
            .evidence
            .iter()
            .map(|item| MemoryEvidenceView {
                path: item.path.clone(),
                hash: item.hash.clone(),
                captured_at: item.captured_at,
            })
            .collect(),
        created_at: record.created_at,
        updated_at: record.updated_at,
        last_used_at: record.last_used_at,
        expires_at: record.expires_at,
        retention: record.retention.as_str().to_string(),
        superseded_by: record.superseded_by.clone(),
    }
}

impl SessionMemoryPort {
    pub(crate) fn now_ms(&self) -> i64 {
        omnicode_kernel::now_ms().max(0)
    }

    pub(crate) fn open(&self) -> Result<MemoryStore, String> {
        MemoryStore::open_with_limit(&self.settings.dir, self.settings.max_content_chars)
            .map_err(|error| error.to_string())
    }

    pub(crate) fn emit(&self, payload: Value) {
        emit_memory_updated(&self.handle, payload);
    }

    pub(crate) fn scope_view(&self) -> omnicode_memory::ScopeView {
        scope_view_for(&self.cwd, Some(&self.handle.id()))
    }
}
