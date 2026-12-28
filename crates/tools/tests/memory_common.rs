//! Shared fake MemoryPort for tool tests (spec 0022c).
#![allow(dead_code)]

use std::sync::{Arc, Mutex};

use omnicode_tools::ToolContext;
use omnicode_tools::memory_port::{
    CuratedMemoryRequest, CuratedMemoryResult, MemoryForgetRequest, MemoryForgetResult,
    MemoryManageRequest, MemoryManageResult, MemoryPort, MemoryRecordView, MemorySaveRequest,
    MemorySaveResult, MemorySearchHit, MemorySearchRequest, MemorySearchResult,
};

#[derive(Default)]
pub struct FakeMemoryPort {
    pub searches: Mutex<Vec<MemorySearchRequest>>,
    pub saves: Mutex<Vec<MemorySaveRequest>>,
    pub forgets: Mutex<Vec<MemoryForgetRequest>>,
    pub manages: Mutex<Vec<MemoryManageRequest>>,
    pub curated: Mutex<Vec<CuratedMemoryRequest>>,
    pub search_result: Mutex<Option<Result<MemorySearchResult, String>>>,
    pub save_result: Mutex<Option<Result<MemorySaveResult, String>>>,
    pub forget_result: Mutex<Option<Result<MemoryForgetResult, String>>>,
    pub manage_result: Mutex<Option<Result<MemoryManageResult, String>>>,
    pub curated_result: Mutex<Option<Result<CuratedMemoryResult, String>>>,
}

impl FakeMemoryPort {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn ctx(self: &Arc<Self>) -> ToolContext {
        ToolContext::new("/tmp").with_memory_port(self.clone())
    }
}

impl MemoryPort for FakeMemoryPort {
    fn search(&self, request: MemorySearchRequest) -> Result<MemorySearchResult, String> {
        self.searches.lock().unwrap().push(request);
        self.search_result
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| {
                Ok(MemorySearchResult {
                    hits: Vec::new(),
                    complete: true,
                    reason: None,
                })
            })
    }

    fn save(&self, request: MemorySaveRequest) -> Result<MemorySaveResult, String> {
        self.saves.lock().unwrap().push(request);
        self.save_result.lock().unwrap().clone().unwrap_or_else(|| {
            Ok(MemorySaveResult {
                record: None,
                pending_id: None,
                queued: false,
                message: "no result configured".into(),
            })
        })
    }

    fn forget(&self, request: MemoryForgetRequest) -> Result<MemoryForgetResult, String> {
        self.forgets.lock().unwrap().push(request);
        self.forget_result
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| {
                Ok(MemoryForgetResult {
                    status: "not_found".into(),
                    record: None,
                    message: None,
                })
            })
    }

    fn manage(&self, request: MemoryManageRequest) -> Result<MemoryManageResult, String> {
        self.manages.lock().unwrap().push(request);
        self.manage_result
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| {
                Ok(MemoryManageResult {
                    action: "list".into(),
                    records: Vec::new(),
                    affected_ids: Vec::new(),
                    summary: String::new(),
                })
            })
    }

    fn curated(&self, request: CuratedMemoryRequest) -> Result<CuratedMemoryResult, String> {
        self.curated.lock().unwrap().push(request);
        self.curated_result
            .lock()
            .unwrap()
            .clone()
            .unwrap_or_else(|| {
                Ok(CuratedMemoryResult {
                    target: "memory".into(),
                    action: "add".into(),
                    changed: true,
                    message: "Entry added.".into(),
                    usage: "1% — 23/2,200 chars".into(),
                    entry_count: 1,
                    entries: vec!["the project uses sqlite".into()],
                    rendered_block: Some(
                        "════ MEMORY (your personal notes) [1% — 23/2,200 chars]\n════\nthe project uses sqlite"
                            .into(),
                    ),
                })
            })
    }
}

pub fn record(id: &str, content: &str, trust: &str, scope: &str, stale: bool) -> MemoryRecordView {
    MemoryRecordView {
        id: id.into(),
        content: content.into(),
        scope: scope.into(),
        scope_key: scope.into(),
        trust: trust.into(),
        sensitivity: "normal".into(),
        status: "active".into(),
        provenance: if trust == "unverified" {
            "agent".into()
        } else {
            "user".into()
        },
        stale,
        legal_hold: false,
        tags: vec![],
        evidence: vec![],
        created_at: 10,
        updated_at: 20,
        last_used_at: None,
        expires_at: None,
        retention: "persistent".into(),
        superseded_by: None,
    }
}

pub fn hit(record: MemoryRecordView, score: f64) -> MemorySearchHit {
    MemorySearchHit {
        record,
        score,
        matched_groups: 1,
        total_groups: 1,
    }
}
