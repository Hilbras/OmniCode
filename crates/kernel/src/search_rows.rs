//! Row mappers from the search projection to [`SearchHit`].

use rusqlite::Row;

use crate::search::SearchHit;
use crate::search_text::{SearchKind, snippet_from_text};

pub(crate) fn message_id(session_id: &str, seq: u64) -> String {
    format!("{session_id}:{seq}")
}

pub(crate) fn row_text_hit(row: &Row<'_>) -> rusqlite::Result<SearchHit> {
    let session_id: String = row.get(0)?;
    let seq = row.get::<_, i64>(2)? as u64;
    let role = SearchKind::parse(&row.get::<_, String>(4)?).unwrap_or(SearchKind::Tool);
    let text: String = row.get(6)?;
    Ok(SearchHit {
        message_id: message_id(&session_id, seq),
        session_id,
        agent_id: row.get(1)?,
        seq,
        kind: row.get(3)?,
        role,
        ts: row.get(5)?,
        snippet: snippet_from_text(&text, ""),
        session_title: row.get(7)?,
        work_dir: row.get(8)?,
    })
}

pub(crate) fn row_fts_hit(row: &Row<'_>) -> rusqlite::Result<SearchHit> {
    let session_id: String = row.get(0)?;
    let seq = row.get::<_, i64>(2)? as u64;
    let role = SearchKind::parse(&row.get::<_, String>(4)?).unwrap_or(SearchKind::Tool);
    Ok(SearchHit {
        message_id: message_id(&session_id, seq),
        session_id,
        agent_id: row.get(1)?,
        seq,
        kind: row.get(3)?,
        role,
        ts: row.get(5)?,
        snippet: row.get(6)?,
        session_title: row.get(7)?,
        work_dir: row.get(8)?,
    })
}
