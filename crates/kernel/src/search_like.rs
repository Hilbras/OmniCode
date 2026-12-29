//! LIKE fallback queries used when FTS5 is unavailable.

use rusqlite::types::Value;
use rusqlite::{Connection, params_from_iter};

use crate::Result;
use crate::search::{SearchHit, SearchQuery};
use crate::search_rows::row_text_hit;
use crate::search_text::{snippet_from_text, terms};

pub(crate) fn escape_like(term: &str) -> String {
    term.replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

pub(crate) fn like_filter(query: &SearchQuery) -> (String, Vec<Value>) {
    let mut clauses = Vec::new();
    let mut values = Vec::new();
    for term in terms(&query.text) {
        clauses.push("d.text LIKE ? ESCAPE '\\'".to_string());
        values.push(Value::Text(format!("%{}%", escape_like(&term))));
    }
    if let Some(session_id) = &query.session_id {
        clauses.push("d.session_id = ?".into());
        values.push(Value::Text(session_id.clone()));
    }
    if let Some(agent_id) = &query.agent_id {
        clauses.push("d.agent_id = ?".into());
        values.push(Value::Text(agent_id.clone()));
    }
    if let Some(kind) = query.kind {
        clauses.push("d.role = ?".into());
        values.push(Value::Text(kind.as_str().into()));
    }
    if let Some(since) = query.since_ms {
        clauses.push("d.ts >= ?".into());
        values.push(Value::Integer(since));
    }
    if let Some(until) = query.until_ms {
        clauses.push("d.ts <= ?".into());
        values.push(Value::Integer(until));
    }
    if let Some(project) = &query.project {
        clauses.push("s.work_dir = ?".into());
        values.push(Value::Text(project.clone()));
    }
    (clauses.join(" AND "), values)
}

pub(crate) fn query_hits_like(conn: &Connection, query: &SearchQuery) -> Result<Vec<SearchHit>> {
    let (filter, mut values) = like_filter(query);
    if filter.is_empty() {
        return Ok(Vec::new());
    }
    values.push(Value::Integer(query.limit as i64));
    values.push(Value::Integer(query.offset as i64));
    let sql = format!(
        "SELECT d.session_id, d.agent_id, d.seq, d.kind, d.role, d.ts, d.text,
                s.title, s.work_dir
         FROM search_docs d LEFT JOIN sessions s ON s.id = d.session_id
         WHERE {filter}
         ORDER BY d.ts DESC, d.seq DESC LIMIT ? OFFSET ?"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map(params_from_iter(values), |row| {
        let mut hit = row_text_hit(row)?;
        let text: String = row.get(6)?;
        hit.snippet = snippet_from_text(&text, &query.text);
        Ok(hit)
    })?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row?);
    }
    Ok(out)
}

pub(crate) fn count_like(conn: &Connection, query: &SearchQuery) -> Result<u64> {
    let (filter, values) = like_filter(query);
    if filter.is_empty() {
        return Ok(0);
    }
    let sql = format!(
        "SELECT COUNT(*) FROM search_docs d LEFT JOIN sessions s ON s.id = d.session_id WHERE {filter}"
    );
    let count: i64 = conn.query_row(&sql, params_from_iter(values), |row| row.get(0))?;
    Ok(count as u64)
}
