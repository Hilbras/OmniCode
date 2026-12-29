//! Search projection schema, FTS5 migration and reindexing from the projected
//! `events` table (which is itself derived from wire logs).

use omnicode_protocol::EventRecord;
use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;
use crate::index::Index;
use crate::search_text::extract_search_doc;

/// Schema version stored in `PRAGMA user_version`.
pub const SEARCH_SCHEMA_VERSION: i64 = 2;

const DOCS_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS search_docs (
    doc_id INTEGER PRIMARY KEY,
    session_id TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    role TEXT NOT NULL,
    ts INTEGER NOT NULL,
    text TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS search_docs_key
    ON search_docs (session_id, agent_id, seq);
CREATE INDEX IF NOT EXISTS search_docs_session
    ON search_docs (session_id, seq);
CREATE INDEX IF NOT EXISTS search_docs_ts ON search_docs (ts);
"#;

pub(crate) fn table_exists(conn: &Connection, name: &str) -> Result<bool> {
    let exists: i64 = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
        params![name],
        |row| row.get(0),
    )?;
    Ok(exists != 0)
}

/// Create/migrate the search projection. Returns whether FTS5 is available.
///
/// Existing databases with the legacy `events_fts` table are migrated: the old
/// table is dropped, `search_docs`/`search_fts` are created, and documents are
/// reindexed from the projected `events` table.
pub(crate) fn init_search_schema(conn: &Connection) -> Result<bool> {
    let old_fts = table_exists(conn, "events_fts")?;
    if old_fts {
        conn.execute_batch("DROP TABLE IF EXISTS events_fts;")?;
    }
    let had_docs = table_exists(conn, "search_docs")?;
    conn.execute_batch(DOCS_SCHEMA)?;
    let fts = ensure_fts(conn);
    let version: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    if !had_docs || old_fts || version < SEARCH_SCHEMA_VERSION {
        conn.execute_batch("DELETE FROM search_docs;")?;
        reindex_from_events(conn)?;
        conn.execute_batch(&format!("PRAGMA user_version = {SEARCH_SCHEMA_VERSION};"))?;
    }
    Ok(fts)
}

fn ensure_fts(conn: &Connection) -> bool {
    let existed = table_exists(conn, "search_fts").unwrap_or(false);
    let created = conn.execute_batch(
        r#"
        CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(
            text,
            content='search_docs',
            content_rowid='doc_id',
            tokenize='porter unicode61'
        );
        CREATE TRIGGER IF NOT EXISTS search_docs_ai AFTER INSERT ON search_docs BEGIN
            INSERT INTO search_fts(rowid, text) VALUES (new.doc_id, new.text);
        END;
        CREATE TRIGGER IF NOT EXISTS search_docs_ad AFTER DELETE ON search_docs BEGIN
            INSERT INTO search_fts(search_fts, rowid, text)
                VALUES('delete', old.doc_id, old.text);
        END;
        "#,
    );
    match created {
        Ok(()) => {
            if !existed {
                let docs: i64 = conn
                    .query_row("SELECT COUNT(*) FROM search_docs", [], |row| row.get(0))
                    .unwrap_or(0);
                if docs > 0 {
                    let _ =
                        conn.execute("INSERT INTO search_fts(search_fts) VALUES('rebuild')", []);
                }
            }
            true
        }
        Err(error) => {
            tracing::warn!(%error, "FTS5 unavailable; search falls back to LIKE");
            false
        }
    }
}

fn reindex_from_events(conn: &Connection) -> Result<u64> {
    let rows: Vec<(String, String, i64, String, i64, String)> = {
        let mut stmt = conn.prepare(
            "SELECT session_id, agent_id, seq, kind, ts, payload
             FROM events ORDER BY ts ASC, seq ASC",
        )?;
        let mapped = stmt.query_map([], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in mapped {
            out.push(row?);
        }
        out
    };
    let mut count = 0u64;
    for (session_id, agent_id, seq, kind, ts, payload) in rows {
        let Ok(payload) = serde_json::from_str::<serde_json::Value>(&payload) else {
            continue;
        };
        let Some(doc) = extract_search_doc(&kind, &payload) else {
            continue;
        };
        let changed = conn.execute(
            "INSERT OR IGNORE INTO search_docs
                (session_id, agent_id, seq, kind, role, ts, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                session_id,
                agent_id,
                seq,
                doc.kind,
                doc.role.as_str(),
                ts,
                doc.text
            ],
        )?;
        count += changed as u64;
    }
    Ok(count)
}

impl Index {
    /// Project one durable event into the search document table (no-op for
    /// kinds that are not searchable).
    pub(crate) fn index_event_doc(&self, record: &EventRecord) -> Result<()> {
        let Some(doc) = extract_search_doc(&record.kind, &record.payload) else {
            return Ok(());
        };
        self.conn.execute(
            "INSERT OR IGNORE INTO search_docs
                (session_id, agent_id, seq, kind, role, ts, text)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                record.session_id,
                record.agent_id,
                record.seq as i64,
                doc.kind,
                doc.role.as_str(),
                record.ts,
                doc.text
            ],
        )?;
        Ok(())
    }

    pub(crate) fn remove_session_docs(&self, session_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM search_docs WHERE session_id = ?1",
            params![session_id],
        )?;
        Ok(())
    }

    /// Number of indexed search documents.
    pub fn search_docs_count(&self) -> Result<u64> {
        let count: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM search_docs", [], |row| row.get(0))?;
        Ok(count as u64)
    }

    /// Clear every projected table (used by a full rebuild from wire logs).
    pub fn clear_projection(&self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM search_docs; DELETE FROM events; DELETE FROM inbox; DELETE FROM sessions;",
        )?;
        Ok(())
    }

    /// Highest indexed event sequence for one session/agent.
    pub fn max_indexed_seq(&self, session_id: &str, agent_id: &str) -> Result<Option<u64>> {
        let max: Option<i64> = self
            .conn
            .query_row(
                "SELECT MAX(seq) FROM events WHERE session_id = ?1 AND agent_id = ?2",
                params![session_id, agent_id],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(max.map(|n| n as u64))
    }
}
