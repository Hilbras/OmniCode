//! Session search layer (spec 0023b): filtered session/global queries over the
//! kernel FTS projection, live tail for unindexed open-session events,
//! browse-around, optional auxiliary summary and the `SearchPort` adapter.

use std::sync::Arc;

use omnicode_kernel::limits::SEARCH_MAX_LIMIT;
use omnicode_protocol::EventRecord;
use omnicode_session::{MAIN_AGENT, SessionStore};
use omnicode_tools::{SearchHitView, SearchPort, SearchRequestView, SearchResponseView};

use crate::errors::{SdkError, SdkResult};
use crate::harness::Harness;
use crate::session::SessionHandle;

pub use omnicode_kernel::{
    SearchHit, SearchKind, SearchLimits, SearchPage, SearchQuery, parse_message_id,
    parse_time_bound,
};

/// Search the store index directly (used by `CLI session search` and hosts).
pub fn search_store(
    store: &SessionStore,
    query: &SearchQuery,
    limits: SearchLimits,
) -> SdkResult<SearchPage> {
    store
        .index()
        .search_with_limits(query, limits)
        .map_err(SdkError::from)
}

impl Harness {
    /// Search all sessions in this harness' home (index only).
    pub fn search_sessions(&self, query: &SearchQuery) -> SdkResult<SearchPage> {
        self.search_sessions_with(query, SearchLimits::default())
    }

    /// Search all sessions with explicit scan limits.
    pub fn search_sessions_with(
        &self,
        query: &SearchQuery,
        limits: SearchLimits,
    ) -> SdkResult<SearchPage> {
        let store = self
            .store
            .lock()
            .map_err(|error| SdkError::internal(error.to_string()))?;
        search_store(&store, query, limits)
    }
}

impl SessionHandle {
    /// Search sessions through the same kernel layer, merging any unindexed
    /// live tail events of this open session.
    pub fn search_sessions(&self, query: &SearchQuery) -> SdkResult<SearchPage> {
        self.search_sessions_with(query, SearchLimits::default())
    }

    pub fn search_sessions_with(
        &self,
        query: &SearchQuery,
        limits: SearchLimits,
    ) -> SdkResult<SearchPage> {
        self.search_live(query, limits)
    }

    /// Convenience text query for the current/global index.
    pub fn search_sessions_text(&self, text: &str, limit: usize) -> SdkResult<SearchPage> {
        self.search_sessions(&SearchQuery::new(text).with_window(0, limit))
    }

    fn search_index(&self, query: &SearchQuery, limits: SearchLimits) -> SdkResult<SearchPage> {
        self.with_store(|store| {
            store
                .index()
                .search_with_limits(query, limits)
                .map_err(SdkError::from)
        })
    }

    fn search_live(&self, query: &SearchQuery, limits: SearchLimits) -> SdkResult<SearchPage> {
        let normalized = query.normalized();
        if normalized.text.is_empty() {
            return self.search_index(&normalized, limits);
        }
        let id = self.id();
        let meta = self.meta();
        let tail_scope = normalized
            .session_id
            .as_deref()
            .is_none_or(|session| session == id)
            && normalized
                .agent_id
                .as_deref()
                .is_none_or(|agent| agent == MAIN_AGENT);
        if !tail_scope {
            return self.search_index(&normalized, limits);
        }
        let tail_records: Vec<EventRecord> = self.with_store(|store| {
            let watermark = store
                .index()
                .max_indexed_seq(&id, MAIN_AGENT)
                .map_err(SdkError::from)?;
            let records = store.records(&id, MAIN_AGENT).map_err(SdkError::from)?;
            Ok(records
                .into_iter()
                .filter(|record| record.seq > watermark.unwrap_or(0))
                .collect())
        })?;
        let tail = if tail_records.is_empty() {
            Vec::new()
        } else {
            omnicode_kernel::tail_hits(
                &tail_records,
                &normalized,
                Some(&meta.title),
                Some(&meta.work_dir),
            )
        };
        if tail.is_empty() {
            return self.search_index(&normalized, limits);
        }
        let desired = normalized.offset.saturating_add(normalized.limit);
        if desired > SEARCH_MAX_LIMIT {
            // Live-tail merging is bounded to the first page window; larger
            // offsets still search the indexed projection normally.
            return self.search_index(&normalized, limits);
        }
        let mut base_query = normalized.clone();
        base_query.offset = 0;
        base_query.limit = desired;
        let base = self.search_index(&base_query, limits)?;
        let mut merged = base.hits;
        merged.extend(tail.iter().cloned());
        merged.sort_by(|left, right| {
            right
                .ts
                .cmp(&left.ts)
                .then_with(|| right.seq.cmp(&left.seq))
                .then_with(|| left.message_id.cmp(&right.message_id))
        });
        merged.dedup_by(|left, right| left.message_id == right.message_id);
        let total = base.total.map(|total| total + tail.len() as u64);
        let hits: Vec<SearchHit> = merged
            .into_iter()
            .skip(normalized.offset)
            .take(normalized.limit)
            .collect();
        let has_more = match total {
            Some(total) => normalized.offset as u64 + (hits.len() as u64) < total,
            None => hits.len() >= normalized.limit,
        };
        Ok(SearchPage {
            hits,
            total,
            has_more,
            complete: base.complete,
            reason: base.reason,
            offset: normalized.offset,
            limit: normalized.limit,
            live_tail: tail.len(),
        })
    }
}

/// Host `SearchPort` backed by a live session handle.
pub struct SessionSearchPort {
    handle: SessionHandle,
}

/// Build the `SearchPort` injected into tool contexts for one session.
pub fn search_port(handle: &SessionHandle) -> Arc<dyn SearchPort> {
    Arc::new(SessionSearchPort {
        handle: handle.clone(),
    })
}

impl SearchPort for SessionSearchPort {
    fn search_sessions(&self, query: &str, limit: usize) -> Result<Vec<String>, String> {
        let page = self
            .handle
            .search_sessions(&SearchQuery::new(query).with_window(0, limit.min(SEARCH_MAX_LIMIT)))
            .map_err(|error| error.message)?;
        Ok(page
            .hits
            .into_iter()
            .map(|hit| format!("{} [{}] {}", hit.message_id, hit.role.as_str(), hit.snippet))
            .collect())
    }

    fn search(&self, request: SearchRequestView) -> Result<SearchResponseView, String> {
        self.execute(request).map_err(|error| error.message)
    }
}

impl SessionSearchPort {
    fn execute(&self, request: SearchRequestView) -> SdkResult<SearchResponseView> {
        let window = request.around_window.clamp(1, 20);
        if let Some(raw) = request
            .around_message_id
            .as_deref()
            .map(str::trim)
            .filter(|raw| !raw.is_empty())
        {
            let (session_id, seq) = match parse_message_id(raw) {
                Some(parsed) => parsed,
                None => match raw.parse::<u64>() {
                    Ok(seq) => (self.handle.id(), seq),
                    Err(_) => {
                        return Err(SdkError::runtime(format!(
                            "invalid message id '{raw}': expected <session_id>:<seq>"
                        )));
                    }
                },
            };
            let hits = self.handle.with_store(|store| {
                store
                    .index()
                    .around(&session_id, seq, window)
                    .map_err(SdkError::from)
            })?;
            let hits: Vec<SearchHitView> = hits.into_iter().map(hit_view).collect();
            return Ok(SearchResponseView {
                total: Some(hits.len() as u64),
                limit: hits.len(),
                hits,
                has_more: false,
                complete: true,
                reason: None,
                offset: 0,
                live_tail: 0,
                summary: None,
                summary_note: None,
                browse: true,
            });
        }
        let kind = match request
            .kind
            .as_deref()
            .map(str::trim)
            .filter(|kind| !kind.is_empty())
        {
            Some(raw) => Some(
                SearchKind::parse(raw)
                    .ok_or_else(|| SdkError::config(format!("invalid search kind '{raw}'")))?,
            ),
            None => None,
        };
        let since_ms = parse_optional_time(request.since.as_deref(), "since")?;
        let until_ms = parse_optional_time(request.until.as_deref(), "until")?;
        let limit = if request.limit == 0 {
            20
        } else {
            request.limit.min(SEARCH_MAX_LIMIT)
        };
        let query = SearchQuery {
            text: request.query.trim().to_string(),
            session_id: trim_opt(request.session_id),
            agent_id: None,
            project: trim_opt(request.project),
            kind,
            since_ms,
            until_ms,
            offset: request.offset,
            limit,
        }
        .normalized();
        if query.text.is_empty() {
            return Err(SdkError::config(
                "Provide a non-empty query or an around message id.",
            ));
        }
        let page = self.handle.search_sessions(&query)?;
        let (summary, summary_note) = if request.summarize {
            self.summarize(&query.text, &page)
        } else {
            (None, None)
        };
        Ok(SearchResponseView {
            hits: page.hits.into_iter().map(hit_view).collect(),
            total: page.total,
            has_more: page.has_more,
            complete: page.complete,
            reason: page.reason,
            offset: page.offset,
            limit: page.limit,
            live_tail: page.live_tail,
            summary,
            summary_note,
            browse: false,
        })
    }

    fn summarize(&self, query: &str, page: &SearchPage) -> (Option<String>, Option<String>) {
        if page.hits.is_empty() {
            return (None, Some("no matching messages to summarize".to_string()));
        }
        let config = match omnicode_config::read_file(&self.handle.home().join("config.toml")) {
            Ok(config) => config.unwrap_or_default(),
            Err(error) => {
                return (None, Some(format!("could not read config: {error}")));
            }
        };
        if !crate::runtime_config::auxiliary_task_configured(
            &config,
            omnicode_providers::AuxTask::SearchSummary,
        ) {
            return (
                None,
                Some(
                    "search summary route is not configured (add [auxiliary.search_summary])"
                        .to_string(),
                ),
            );
        }
        match crate::search_summary::summarize(&self.handle, &config, query, page) {
            Ok(summary) => (Some(summary), None),
            Err(error) => (None, Some(format!("search summary failed: {error}"))),
        }
    }
}

fn trim_opt(value: Option<String>) -> Option<String> {
    value
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn parse_optional_time(raw: Option<&str>, name: &str) -> SdkResult<Option<i64>> {
    let Some(raw) = raw.map(str::trim).filter(|raw| !raw.is_empty()) else {
        return Ok(None);
    };
    parse_time_bound(raw)
        .map(Some)
        .ok_or_else(|| SdkError::config(format!("invalid {name} time bound '{raw}'")))
}

fn hit_view(hit: SearchHit) -> SearchHitView {
    SearchHitView {
        session_id: hit.session_id,
        agent_id: hit.agent_id,
        seq: hit.seq,
        message_id: hit.message_id,
        kind: hit.kind,
        role: hit.role.as_str().to_string(),
        ts: hit.ts,
        snippet: hit.snippet,
        session_title: hit.session_title,
        work_dir: hit.work_dir,
    }
}
