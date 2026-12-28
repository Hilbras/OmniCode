//! Rebuildable SQLite projection (WAL + FTS5) derived from the wire logs.
//!
//! The projection is disposable: delete `index/omnicode.db` and rebuild from
//! `sessions/*/agents/*/wire.jsonl` at any time.

use std::path::Path;

use omnicode_protocol::{EventRecord, SessionMeta};
use rusqlite::{Connection, OptionalExtension, params};

use crate::Result;

const SCHEMA: &str = r#"
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS sessions (
    id TEXT PRIMARY KEY,
    title TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    main_agent TEXT NOT NULL,
    forked_from TEXT,
    work_dir TEXT NOT NULL DEFAULT '',
    last_prompt TEXT,
    custom_title INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS events (
    session_id TEXT NOT NULL,
    agent_id TEXT NOT NULL,
    seq INTEGER NOT NULL,
    kind TEXT NOT NULL,
    ts INTEGER NOT NULL,
    hash TEXT NOT NULL,
    payload TEXT NOT NULL,
    PRIMARY KEY (session_id, agent_id, seq)
);

CREATE INDEX IF NOT EXISTS events_kind ON events (kind, ts);
CREATE INDEX IF NOT EXISTS events_session ON events (session_id, seq);

CREATE TABLE IF NOT EXISTS inbox (
    session_id TEXT NOT NULL,
    item_id TEXT NOT NULL,
    kind TEXT NOT NULL,
    text TEXT,
    payload TEXT NOT NULL,
    resume INTEGER NOT NULL DEFAULT 1,
    seq INTEGER NOT NULL,
    status TEXT NOT NULL DEFAULT 'pending',
    delivered_seq INTEGER,
    PRIMARY KEY (session_id, item_id)
);

CREATE INDEX IF NOT EXISTS inbox_item ON inbox (item_id);
CREATE INDEX IF NOT EXISTS inbox_pending ON inbox (session_id, status, seq);
"#;

/// SQLite index over sessions and events.
pub struct Index {
    pub(crate) conn: Connection,
    fts: bool,
}

impl Index {
    /// Open or create the index at `path`.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.execute_batch(SCHEMA)?;
        ensure_session_columns(&conn)?;
        let fts = Self::try_init_fts(&conn);
        Ok(Self { conn, fts })
    }

    /// In-memory index (tests).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(SCHEMA)?;
        ensure_session_columns(&conn)?;
        let fts = Self::try_init_fts(&conn);
        Ok(Self { conn, fts })
    }

    fn try_init_fts(conn: &Connection) -> bool {
        let ok = conn
            .execute_batch(
                r#"
                CREATE VIRTUAL TABLE IF NOT EXISTS events_fts USING fts5(
                    session_id UNINDEXED, agent_id UNINDEXED, seq UNINDEXED, text
                );
                "#,
            )
            .is_ok();
        if !ok {
            tracing::warn!("FTS5 unavailable; falling back to LIKE search");
        }
        ok
    }

    pub fn has_fts(&self) -> bool {
        self.fts
    }

    /// Upsert session metadata.
    pub fn upsert_session(&self, meta: &SessionMeta) -> Result<()> {
        self.conn.execute(
            "INSERT INTO sessions
                 (id, title, created_at, updated_at, main_agent, forked_from, work_dir, last_prompt, custom_title)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(id) DO UPDATE SET
                 title=excluded.title,
                 updated_at=excluded.updated_at,
                 main_agent=excluded.main_agent,
                 forked_from=excluded.forked_from,
                 work_dir=excluded.work_dir,
                 last_prompt=excluded.last_prompt,
                 custom_title=excluded.custom_title",
            params![
                meta.id,
                meta.title,
                meta.created_at,
                meta.updated_at,
                meta.main_agent,
                meta.forked_from,
                meta.work_dir,
                meta.last_prompt,
                meta.custom_title as i64
            ],
        )?;
        Ok(())
    }

    /// Insert an event row (ignored if already present).
    pub fn insert_event(&self, record: &EventRecord) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO events (session_id, agent_id, seq, kind, ts, hash, payload)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                record.session_id,
                record.agent_id,
                record.seq as i64,
                record.kind,
                record.ts,
                record.hash,
                record.payload.to_string()
            ],
        )?;
        if self.fts {
            let text = record.payload.to_string();
            self.conn.execute(
                "INSERT INTO events_fts (session_id, agent_id, seq, text) VALUES (?1, ?2, ?3, ?4)",
                params![record.session_id, record.agent_id, record.seq as i64, text],
            )?;
        }
        self.apply_inbox_event(record)?;
        Ok(())
    }

    /// List sessions, most recently updated first.
    pub fn list_sessions(&self) -> Result<Vec<SessionMeta>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {SESSION_COLUMNS} FROM sessions ORDER BY updated_at DESC, id DESC"
        ))?;
        let rows = stmt.query_map([], row_session)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Fetch one session's metadata.
    pub fn get_session(&self, id: &str) -> Result<Option<SessionMeta>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {SESSION_COLUMNS} FROM sessions WHERE id = ?1"),
                params![id],
                row_session,
            )
            .optional()?)
    }

    /// Remove a session and all its indexed events.
    pub fn delete_session(&self, id: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM events WHERE session_id = ?1", params![id])?;
        self.conn
            .execute("DELETE FROM inbox WHERE session_id = ?1", params![id])?;
        if self.fts {
            let _ = self
                .conn
                .execute("DELETE FROM events_fts WHERE session_id = ?1", params![id]);
        }
        self.conn
            .execute("DELETE FROM sessions WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Search event payloads. Uses FTS5 when available, else LIKE.
    pub fn search_events(&self, query: &str, limit: usize) -> Result<Vec<EventRecord>> {
        let limit = limit.clamp(1, 500) as i64;
        if self.fts {
            let q = fts_query(query);
            let mut stmt = self.conn.prepare(
                "SELECT e.session_id, e.agent_id, e.seq, e.kind, e.ts, e.hash, e.payload
                 FROM events_fts f JOIN events e
                   ON e.session_id = f.session_id AND e.agent_id = f.agent_id AND e.seq = f.seq
                 WHERE events_fts MATCH ?1
                 ORDER BY f.rank LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![q, limit], row_to_record)?;
            return collect(rows);
        }
        let like = format!("%{}%", query.replace('%', "\\%").replace('_', "\\_"));
        let mut stmt = self.conn.prepare(
            "SELECT session_id, agent_id, seq, kind, ts, hash, payload
             FROM events WHERE payload LIKE ?1 ESCAPE '\\' ORDER BY ts DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![like, limit], row_to_record)?;
        collect(rows)
    }

    /// Number of indexed events.
    pub fn event_count(&self) -> Result<u64> {
        let n: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM events", [], |row| row.get(0))?;
        Ok(n as u64)
    }
}

const SESSION_COLUMNS: &str = "id, title, created_at, updated_at, main_agent, forked_from, work_dir, last_prompt, custom_title";

fn row_session(row: &rusqlite::Row<'_>) -> rusqlite::Result<SessionMeta> {
    let custom: i64 = row.get(8)?;
    Ok(SessionMeta {
        id: row.get(0)?,
        title: row.get(1)?,
        created_at: row.get(2)?,
        updated_at: row.get(3)?,
        main_agent: row.get(4)?,
        forked_from: row.get(5)?,
        fork_at_seq: None,
        work_dir: row.get::<_, Option<String>>(6)?.unwrap_or_default(),
        last_prompt: row.get(7)?,
        custom_title: custom != 0,
    })
}

/// Add columns introduced after the first schema to an existing database.
fn ensure_session_columns(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("PRAGMA table_info(sessions)")?;
    let mut existing: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for name in rows {
        existing.insert(name?);
    }
    for (name, ddl) in [
        ("work_dir", "TEXT NOT NULL DEFAULT ''"),
        ("last_prompt", "TEXT"),
        ("custom_title", "INTEGER NOT NULL DEFAULT 0"),
    ] {
        if !existing.contains(name) {
            conn.execute_batch(&format!("ALTER TABLE sessions ADD COLUMN {name} {ddl}"))?;
        }
    }
    Ok(())
}

fn row_to_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<EventRecord> {
    let payload_text: String = row.get(6)?;
    let payload = serde_json::from_str(&payload_text).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(6, rusqlite::types::Type::Text, Box::new(e))
    })?;
    Ok(EventRecord {
        v: omnicode_protocol::WIRE_VERSION,
        seq: row.get::<_, i64>(2)? as u64,
        session_id: row.get(0)?,
        agent_id: row.get(1)?,
        kind: row.get(3)?,
        ts: row.get(4)?,
        payload,
        prev: String::new(),
        hash: row.get(5)?,
    })
}

fn collect(
    rows: rusqlite::MappedRows<'_, impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<EventRecord>>,
) -> Result<Vec<EventRecord>> {
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

/// Turn a user string into a safe FTS5 match expression (quoted terms, AND).
fn fts_query(query: &str) -> String {
    let terms: Vec<String> = query
        .split_whitespace()
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"", t.replace('"', "\"\"")))
        .collect();
    if terms.is_empty() {
        "\"\"".to_string()
    } else {
        terms.join(" ")
    }
}
