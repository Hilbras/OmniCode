//! Index search methods: filtered FTS queries, snippets, pagination, honest
//! incomplete results, large-scan worker and browse-around queries.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;
use crate::index::Index;
use crate::limits::{SEARCH_SNIPPET_CLOSE, SEARCH_SNIPPET_OPEN};
use crate::search::{
    REASON_SCAN_BUDGET, REASON_TIME_BUDGET, REASON_WORKER_FAILED, SearchHit, SearchLimits,
    SearchPage, SearchQuery,
};
use crate::search_like::{count_like, query_hits_like};
use crate::search_rows::{row_fts_hit, row_text_hit};
use crate::search_schema::table_exists;
use crate::search_text::fts_query;

impl Index {
    /// Search indexed event text with default scan limits.
    pub fn search(&self, query: &SearchQuery) -> Result<SearchPage> {
        self.search_with_limits(query, SearchLimits::default())
    }

    /// Search indexed event text with explicit scan limits.
    pub fn search_with_limits(
        &self,
        query: &SearchQuery,
        limits: SearchLimits,
    ) -> Result<SearchPage> {
        let query = query.normalized();
        if query.text.is_empty() {
            return Ok(SearchPage::empty(&query));
        }
        let total_docs = self.search_docs_count()?;
        if self.path.is_some() && total_docs as usize > limits.worker_threshold_docs {
            let path: PathBuf = self.path.clone().unwrap_or_default();
            let worker_query = query.clone();
            let spawned = std::thread::Builder::new()
                .name("omnicode-search".into())
                .spawn(move || -> Result<SearchPage> {
                    let conn = Connection::open(&path)?;
                    conn.busy_timeout(Duration::from_millis(500))?;
                    let has_fts = table_exists(&conn, "search_fts").unwrap_or(false);
                    search_on_conn(
                        &conn,
                        has_fts,
                        &worker_query,
                        limits,
                        total_docs,
                        Instant::now(),
                    )
                });
            if let Ok(handle) = spawned {
                return match handle.join() {
                    Ok(result) => result,
                    Err(_) => Ok(SearchPage::incomplete(&query, REASON_WORKER_FAILED)),
                };
            }
        }
        search_on_conn(
            &self.conn,
            self.fts,
            &query,
            limits,
            total_docs,
            Instant::now(),
        )
    }

    /// Documents surrounding `seq` in one session (before, target, after),
    /// used by the `SearchSessions` browse-around mode.
    pub fn around(&self, session_id: &str, seq: u64, window: usize) -> Result<Vec<SearchHit>> {
        let window = window.min(20) as i64;
        let mut before = query_before(&self.conn, session_id, seq, window)?;
        before.reverse();
        let mut hits = before;
        if let Some(target) = query_target(&self.conn, session_id, seq)? {
            hits.push(target);
        }
        hits.extend(query_after(&self.conn, session_id, seq, window)?);
        Ok(hits)
    }
}

fn query_before(
    conn: &Connection,
    session_id: &str,
    seq: u64,
    limit: i64,
) -> Result<Vec<SearchHit>> {
    if limit <= 0 {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT d.session_id, d.agent_id, d.seq, d.kind, d.role, d.ts, d.text,
                s.title, s.work_dir
         FROM search_docs d LEFT JOIN sessions s ON s.id = d.session_id
         WHERE d.session_id = ?1 AND d.seq < ?2
         ORDER BY d.seq DESC, d.ts DESC LIMIT ?3",
    )?;
    let rows = stmt.query_map(params![session_id, seq as i64, limit], row_text_hit)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn query_after(
    conn: &Connection,
    session_id: &str,
    seq: u64,
    limit: i64,
) -> Result<Vec<SearchHit>> {
    if limit <= 0 {
        return Ok(Vec::new());
    }
    let mut stmt = conn.prepare(
        "SELECT d.session_id, d.agent_id, d.seq, d.kind, d.role, d.ts, d.text,
                s.title, s.work_dir
         FROM search_docs d LEFT JOIN sessions s ON s.id = d.session_id
         WHERE d.session_id = ?1 AND d.seq > ?2
         ORDER BY d.seq ASC, d.ts ASC LIMIT ?3",
    )?;
    let rows = stmt.query_map(params![session_id, seq as i64, limit], row_text_hit)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn query_target(conn: &Connection, session_id: &str, seq: u64) -> Result<Option<SearchHit>> {
    Ok(conn
        .query_row(
            "SELECT d.session_id, d.agent_id, d.seq, d.kind, d.role, d.ts, d.text,
                    s.title, s.work_dir
             FROM search_docs d LEFT JOIN sessions s ON s.id = d.session_id
             WHERE d.session_id = ?1 AND d.seq = ?2
             ORDER BY d.ts DESC LIMIT 1",
            params![session_id, seq as i64],
            row_text_hit,
        )
        .optional()?)
}

fn deadline_expired(start: Instant, limits: SearchLimits) -> bool {
    limits.time_budget_ms == 0 || start.elapsed() >= Duration::from_millis(limits.time_budget_ms)
}

fn search_on_conn(
    conn: &Connection,
    has_fts: bool,
    query: &SearchQuery,
    limits: SearchLimits,
    total_docs: u64,
    start: Instant,
) -> Result<SearchPage> {
    if deadline_expired(start, limits) {
        return Ok(SearchPage::incomplete(query, REASON_TIME_BUDGET));
    }
    let mut complete = true;
    let mut reason: Option<String> = None;
    if total_docs as usize > limits.max_scan_docs {
        complete = false;
        reason = Some(REASON_SCAN_BUDGET.to_string());
    }
    let hits = if has_fts {
        query_hits_fts(conn, query)?
    } else {
        query_hits_like(conn, query)?
    };
    if deadline_expired(start, limits) {
        complete = false;
        reason = Some(REASON_TIME_BUDGET.to_string());
    }
    let total = if complete {
        if deadline_expired(start, limits) {
            complete = false;
            reason = Some(REASON_TIME_BUDGET.to_string());
            None
        } else {
            Some(if has_fts {
                count_fts(conn, query)?
            } else {
                count_like(conn, query)?
            })
        }
    } else {
        None
    };
    let has_more = match total {
        Some(total) => query.offset as u64 + (hits.len() as u64) < total,
        None => hits.len() >= query.bounded_limit(),
    };
    Ok(SearchPage {
        hits,
        total,
        has_more,
        complete,
        reason,
        offset: query.offset,
        limit: query.limit,
        live_tail: 0,
    })
}

fn query_hits_fts(conn: &Connection, query: &SearchQuery) -> Result<Vec<SearchHit>> {
    let sql = format!(
        "SELECT d.session_id, d.agent_id, d.seq, d.kind, d.role, d.ts,
                snippet(search_fts, 0, '{SEARCH_SNIPPET_OPEN}', '{SEARCH_SNIPPET_CLOSE}', '…', 12),
                s.title, s.work_dir
         FROM search_fts f
         JOIN search_docs d ON d.doc_id = f.rowid
         LEFT JOIN sessions s ON s.id = d.session_id
         WHERE search_fts MATCH ?1
           AND (?2 IS NULL OR d.session_id = ?2)
           AND (?3 IS NULL OR d.agent_id = ?3)
           AND (?4 IS NULL OR d.role = ?4)
           AND (?5 IS NULL OR d.ts >= ?5)
           AND (?6 IS NULL OR d.ts <= ?6)
           AND (?7 IS NULL OR s.work_dir = ?7)
         ORDER BY bm25(search_fts) ASC, d.ts DESC, d.seq DESC
         LIMIT ?8 OFFSET ?9"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(
        params![
            fts_query(&query.text),
            query.session_id,
            query.agent_id,
            query.kind.map(|kind| kind.as_str()),
            query.since_ms,
            query.until_ms,
            query.project,
            query.limit as i64,
            query.offset as i64
        ],
        row_fts_hit,
    )?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

fn count_fts(conn: &Connection, query: &SearchQuery) -> Result<u64> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*)
         FROM search_fts f
         JOIN search_docs d ON d.doc_id = f.rowid
         LEFT JOIN sessions s ON s.id = d.session_id
         WHERE search_fts MATCH ?1
           AND (?2 IS NULL OR d.session_id = ?2)
           AND (?3 IS NULL OR d.agent_id = ?3)
           AND (?4 IS NULL OR d.role = ?4)
           AND (?5 IS NULL OR d.ts >= ?5)
           AND (?6 IS NULL OR d.ts <= ?6)
           AND (?7 IS NULL OR s.work_dir = ?7)",
        params![
            fts_query(&query.text),
            query.session_id,
            query.agent_id,
            query.kind.map(|kind| kind.as_str()),
            query.since_ms,
            query.until_ms,
            query.project
        ],
        |row| row.get(0),
    )?;
    Ok(count as u64)
}
