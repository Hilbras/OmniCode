//! `MemoryPort` implementation for the session-bound memory adapter (spec 0022c).

use omnicode_memory::{
    CuratedMemory, CuratedTarget, MemoryDraft, MemoryRecord, MemoryStatus, Provenance,
    RetrievalQuery, ReviewQueue, Sensitivity, collect_file_evidence, consolidate_duplicates,
    note_access, retrieve,
};
use omnicode_tools::memory_port::{
    CuratedMemoryRequest, CuratedMemoryResult, MemoryForgetRequest, MemoryForgetResult,
    MemoryManageRequest, MemoryManageResult, MemoryPort, MemorySaveRequest, MemorySaveResult,
    MemorySearchHit, MemorySearchRequest, MemorySearchResult,
};
use serde_json::json;

use crate::memory_control::{MEMORY_DISABLED_MESSAGE, record_event_payload, resolve_scope};
use crate::memory_port::{SessionMemoryPort, record_view};

impl MemoryPort for SessionMemoryPort {
    fn search(&self, request: MemorySearchRequest) -> Result<MemorySearchResult, String> {
        if !self.settings.enabled {
            return Err("Memory is disabled for this session. No memories were searched.".into());
        }
        let mut store = self.open()?;
        let now = self.now_ms();
        let mut query = RetrievalQuery::explicit(request.query, self.scope_view(), now)
            .with_include_unverified(request.include_untrusted);
        if let Some(limit) = request.limit {
            query = query.with_limit(limit);
        }
        let result = retrieve(&store, &query).map_err(|error| error.to_string())?;
        let _ = note_access(&mut store, &result, now);
        let hits = result
            .results
            .into_iter()
            .filter(|hit| {
                request
                    .scope
                    .as_deref()
                    .is_none_or(|scope| hit.record.scope.tier() == scope)
            })
            .map(|hit| MemorySearchHit {
                record: record_view(&hit.record),
                score: hit.score,
                matched_groups: hit.matched_groups,
                total_groups: hit.total_groups,
            })
            .collect();
        Ok(MemorySearchResult {
            hits,
            complete: result.complete,
            reason: result.reason,
        })
    }

    fn save(&self, request: MemorySaveRequest) -> Result<MemorySaveResult, String> {
        if !self.settings.enabled {
            return Err("Memory is disabled for this session. Nothing was changed.".into());
        }
        let now = self.now_ms();
        let content = MemoryRecord::normalize_content_with_limit(
            &request.content,
            self.settings.max_content_chars,
        )
        .map_err(|error| error.to_string())?;
        let scope = resolve_scope(
            request.scope.as_deref(),
            &self.scope_view(),
            Some(&self.handle.id()),
        )
        .map_err(|error| error.message)?;
        let sensitivity = match request.sensitivity.as_deref().unwrap_or("normal") {
            "normal" => Sensitivity::Normal,
            "secret" => Sensitivity::Secret,
            other => {
                return Err(format!(
                    "Invalid sensitivity '{other}'. Use: normal, secret."
                ));
            }
        };
        let evidence = collect_file_evidence(&self.cwd, &request.evidence_paths, now);
        let draft = MemoryDraft::new(content, scope.clone(), Provenance::Agent)
            .with_sensitivity(sensitivity)
            .with_tags(request.tags)
            .with_evidence(evidence);
        if request.review {
            let queue = ReviewQueue::in_dir(&self.settings.dir);
            let (item, created) = queue
                .enqueue(draft, "queued by agent memory_save", now)
                .map_err(|error| error.to_string())?;
            if created {
                self.emit(json!({
                    "id": item.id,
                    "action": "queued",
                    "pending_id": item.id,
                    "scope": scope.tier(),
                    "scope_key": scope.key().unwrap_or_default(),
                    "trust": "unverified",
                    "status": "pending",
                }));
            }
            let message = if created {
                "Pending user approval. Run /memory approve <id> to store it."
            } else {
                "Already queued for user approval."
            };
            return Ok(MemorySaveResult {
                record: None,
                pending_id: Some(item.id),
                queued: true,
                message: message.to_string(),
            });
        }
        let mut store = self.open()?;
        let record = store
            .create(draft, now)
            .map_err(|error| error.to_string())?;
        self.emit(record_event_payload("saved", &record));
        Ok(MemorySaveResult {
            record: Some(record_view(&record)),
            pending_id: None,
            queued: false,
            message: String::new(),
        })
    }

    fn forget(&self, request: MemoryForgetRequest) -> Result<MemoryForgetResult, String> {
        if !self.settings.enabled {
            return Err(MEMORY_DISABLED_MESSAGE.into());
        }
        let mut store = self.open()?;
        let view = self.scope_view();
        let Some(record) = store
            .get_visible(request.id.trim(), &view)
            .map_err(|error| error.to_string())?
        else {
            return Ok(MemoryForgetResult {
                status: "not_found".into(),
                record: None,
                message: None,
            });
        };
        if record.status != MemoryStatus::Active {
            return Ok(MemoryForgetResult {
                status: "not_active".into(),
                message: Some(format!(
                    "Memory {} is already {}. Nothing was changed.",
                    record.id,
                    record.status.as_str()
                )),
                record: Some(record_view(&record)),
            });
        }
        let reason = match request
            .reason
            .as_deref()
            .map(str::trim)
            .filter(|r| !r.is_empty())
        {
            Some(reason) => format!("forgotten by the agent: {reason}"),
            None => "forgotten by the agent".to_string(),
        };
        let updated = store
            .forget(request.id.trim(), &reason, self.now_ms())
            .map_err(|error| error.to_string())?;
        self.emit(record_event_payload("forgotten", &updated));
        Ok(MemoryForgetResult {
            status: "invalidated".into(),
            record: Some(record_view(&updated)),
            message: None,
        })
    }

    fn manage(&self, request: MemoryManageRequest) -> Result<MemoryManageResult, String> {
        if !self.settings.enabled {
            return Err(MEMORY_DISABLED_MESSAGE.into());
        }
        let mut store = self.open()?;
        let view = self.scope_view();
        let now = self.now_ms();
        match request.action.as_str() {
            "list" => {
                let status = request.status.as_deref().unwrap_or("active");
                let limit = request.limit.unwrap_or(50).clamp(1, 100);
                let mut records: Vec<MemoryRecord> = store
                    .list()
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .filter(|record| {
                        record.visible_to(&view)
                            && record.sensitivity != Sensitivity::Secret
                            && request
                                .scope
                                .as_deref()
                                .is_none_or(|scope| record.scope.tier() == scope)
                            && (status == "all" || record.status.as_str() == status)
                    })
                    .collect();
                records.sort_by(|a, b| {
                    b.updated_at
                        .cmp(&a.updated_at)
                        .then_with(|| a.id.cmp(&b.id))
                });
                let truncated = records.len() > limit;
                records.truncate(limit);
                Ok(MemoryManageResult {
                    action: "list".into(),
                    records: records.iter().map(record_view).collect(),
                    affected_ids: Vec::new(),
                    summary: if truncated {
                        "More memories exist; narrow with scope/status or limit.".into()
                    } else {
                        String::new()
                    },
                })
            }
            "show" => {
                let id = request
                    .id
                    .as_deref()
                    .map(str::trim)
                    .filter(|id| !id.is_empty())
                    .ok_or_else(|| "Provide a memory id for action 'show'.".to_string())?;
                let Some(record) = store
                    .get_visible(id, &view)
                    .map_err(|error| error.to_string())?
                else {
                    return Err(format!(
                        "No memory with id {id} is visible to this session."
                    ));
                };
                if record.sensitivity == Sensitivity::Secret {
                    return Err(format!(
                        "Memory {id} is secret and cannot be shown to the model."
                    ));
                }
                Ok(MemoryManageResult {
                    action: "show".into(),
                    records: vec![record_view(&record)],
                    affected_ids: Vec::new(),
                    summary: String::new(),
                })
            }
            "consolidate" => {
                let report =
                    consolidate_duplicates(&mut store, now).map_err(|error| error.to_string())?;
                for (old, _) in &report.superseded {
                    if let Ok(Some(record)) = store.get(old) {
                        self.emit(record_event_payload("superseded", &record));
                    }
                }
                let affected: Vec<String> = report
                    .superseded
                    .iter()
                    .map(|(old, _)| old.clone())
                    .collect();
                Ok(MemoryManageResult {
                    action: "consolidate".into(),
                    records: Vec::new(),
                    affected_ids: affected,
                    summary: format!(
                        "superseded={} skipped_held={} groups={}",
                        report.superseded.len(),
                        report.skipped_held.len(),
                        report.groups_scanned
                    ),
                })
            }
            "expire" => {
                let ids = store.expire_due(now).map_err(|error| error.to_string())?;
                for id in &ids {
                    if let Ok(Some(record)) = store.get(id) {
                        self.emit(record_event_payload("expired", &record));
                    }
                }
                Ok(MemoryManageResult {
                    action: "expire".into(),
                    records: Vec::new(),
                    affected_ids: ids.clone(),
                    summary: format!("expired={}", ids.len()),
                })
            }
            other => Err(format!(
                "Unknown action '{other}'. Use: list, show, consolidate, expire."
            )),
        }
    }

    fn curated(&self, request: CuratedMemoryRequest) -> Result<CuratedMemoryResult, String> {
        if !self.settings.enabled {
            return Err(MEMORY_DISABLED_MESSAGE.into());
        }
        let target = CuratedTarget::parse(&request.target).ok_or_else(|| {
            format!(
                "Invalid memory target '{}'. Use 'memory' or 'user'.",
                request.target
            )
        })?;
        let mut curated = CuratedMemory::load(&self.settings.dir).map_err(|e| e.to_string())?;
        let action = request.action.clone();
        let outcome = match action.as_str() {
            "add" => {
                let content = request
                    .content
                    .as_deref()
                    .ok_or_else(|| "Content is required for 'add' action.".to_string())?;
                curated.add(target, content).map_err(|e| e.to_string())?
            }
            "patch" => {
                let old = request
                    .old_text
                    .as_deref()
                    .ok_or_else(|| "'patch' needs old_text.".to_string())?;
                let new = request
                    .new_text
                    .as_deref()
                    .or(request.content.as_deref())
                    .ok_or_else(|| {
                        "content (the new text) is required for 'patch' action.".to_string()
                    })?;
                curated.patch(target, old, new).map_err(|e| e.to_string())?
            }
            "remove" => {
                let old = request
                    .old_text
                    .as_deref()
                    .ok_or_else(|| "'remove' needs old_text.".to_string())?;
                curated.remove(target, old).map_err(|e| e.to_string())?
            }
            other => {
                return Err(format!(
                    "Unknown action '{other}'. Use: add, patch, remove."
                ));
            }
        };
        let entries = curated.entries(target).to_vec();
        let usage = curated.usage(target).line;
        let rendered = curated.render_block(target);
        let count = entries.len();
        self.emit(json!({
            "id": target.file_name(),
            "action": format!("curated_{action}"),
            "scope": "curated",
            "target": target.key(),
            "changed": outcome.changed,
            "entry_count": count,
            "usage": usage,
        }));
        Ok(CuratedMemoryResult {
            target: target.key().to_string(),
            action,
            changed: outcome.changed,
            message: outcome.message,
            usage,
            entry_count: count,
            entries,
            rendered_block: rendered,
        })
    }
}
