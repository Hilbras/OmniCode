//! Inbox projection over `Events`: rebuildable rows derived from
//! `inbox_enqueued` / `inbox_delivered` records (spec 0050a).

use omnicode_protocol::EventRecord;
use rusqlite::{OptionalExtension, params};

use crate::Result;
use crate::index::Index;

/// One projected inbox row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InboxRow {
    pub session_id: String,
    pub item_id: String,
    pub kind: String,
    pub text: Option<String>,
    pub payload: String,
    pub resume: bool,
    pub seq: u64,
    pub status: String,
    pub delivered_seq: Option<u64>,
}

const COLUMNS: &str =
    "session_id, item_id, kind, text, payload, resume, seq, status, delivered_seq";

fn row_inbox(row: &rusqlite::Row<'_>) -> rusqlite::Result<InboxRow> {
    Ok(InboxRow {
        session_id: row.get(0)?,
        item_id: row.get(1)?,
        kind: row.get(2)?,
        text: row.get(3)?,
        payload: row.get(4)?,
        resume: row.get::<_, i64>(5)? != 0,
        seq: row.get::<_, i64>(6)? as u64,
        status: row.get(7)?,
        delivered_seq: row.get::<_, Option<i64>>(8)?.map(|v| v as u64),
    })
}

impl Index {
    /// Project one inbox event into the inbox table (idempotent).
    pub(crate) fn apply_inbox_event(&self, record: &EventRecord) -> Result<()> {
        match record.kind.as_str() {
            "inbox_enqueued" => {
                let Some(item_id) = record.payload.get("item_id").and_then(|v| v.as_str()) else {
                    return Ok(());
                };
                let kind = record
                    .payload
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .unwrap_or("user");
                let text = record.payload.get("text").and_then(|v| v.as_str());
                let payload = record
                    .payload
                    .get("payload")
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "{}".into());
                let resume = record
                    .payload
                    .get("resume")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                self.conn.execute(
                    "INSERT INTO inbox
                         (session_id, item_id, kind, text, payload, resume, seq, status)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending')
                     ON CONFLICT(session_id, item_id) DO NOTHING",
                    params![
                        record.session_id,
                        item_id,
                        kind,
                        text,
                        payload,
                        resume as i64,
                        record.seq as i64
                    ],
                )?;
            }
            "inbox_delivered" => {
                let Some(item_id) = record.payload.get("item_id").and_then(|v| v.as_str()) else {
                    return Ok(());
                };
                self.conn.execute(
                    "UPDATE inbox SET status = 'delivered', delivered_seq = ?1
                     WHERE session_id = ?2 AND item_id = ?3 AND status = 'pending'",
                    params![record.seq as i64, record.session_id, item_id],
                )?;
            }
            _ => {}
        }
        Ok(())
    }

    /// All rows ever admitted under `item_id` (conflict detection).
    pub fn inbox_lookup(&self, item_id: &str) -> Result<Vec<InboxRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM inbox WHERE item_id = ?1 ORDER BY seq ASC"
        ))?;
        let rows = stmt.query_map(params![item_id], row_inbox)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Fetch one item in one session.
    pub fn inbox_get(&self, session_id: &str, item_id: &str) -> Result<Option<InboxRow>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {COLUMNS} FROM inbox WHERE session_id = ?1 AND item_id = ?2"),
                params![session_id, item_id],
                row_inbox,
            )
            .optional()?)
    }

    /// Pending items for a session in enqueue order.
    pub fn inbox_pending(&self, session_id: &str) -> Result<Vec<InboxRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS} FROM inbox
             WHERE session_id = ?1 AND status = 'pending'
             ORDER BY seq ASC"
        ))?;
        let rows = stmt.query_map(params![session_id], row_inbox)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }
}
