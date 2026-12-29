//! Live-tail search helpers: match unindexed wire records against a search
//! query (used by the SDK for open-session live tail) and parse message ids.

use omnicode_protocol::EventRecord;

use crate::search::{SearchHit, SearchQuery};
use crate::search_rows::message_id;
use crate::search_text::{SearchDoc, extract_search_doc, snippet_from_text, text_matches_query};

/// Match unindexed wire records (live tail) against the query, returning hits
/// in wire order with preview snippets.
pub fn tail_hits(
    records: &[EventRecord],
    query: &SearchQuery,
    session_title: Option<&str>,
    work_dir: Option<&str>,
) -> Vec<SearchHit> {
    let query = query.normalized();
    if query.text.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for record in records {
        if let Some(session_id) = &query.session_id
            && record.session_id != *session_id
        {
            continue;
        }
        if let Some(agent_id) = &query.agent_id
            && record.agent_id != *agent_id
        {
            continue;
        }
        if let Some(since) = query.since_ms
            && record.ts < since
        {
            continue;
        }
        if let Some(until) = query.until_ms
            && record.ts > until
        {
            continue;
        }
        let Some(doc): Option<SearchDoc> = extract_search_doc(&record.kind, &record.payload) else {
            continue;
        };
        if let Some(kind) = query.kind
            && doc.role != kind
        {
            continue;
        }
        if !text_matches_query(&doc.text, &query.text) {
            continue;
        }
        hits.push(SearchHit {
            message_id: message_id(&record.session_id, record.seq),
            session_id: record.session_id.clone(),
            agent_id: record.agent_id.clone(),
            seq: record.seq,
            kind: doc.kind,
            role: doc.role,
            ts: record.ts,
            snippet: snippet_from_text(&doc.text, &query.text),
            session_title: session_title.map(str::to_string),
            work_dir: work_dir.map(str::to_string),
        });
    }
    hits
}

/// Split a `<session_id>:<seq>` message id.
pub fn parse_message_id(raw: &str) -> Option<(String, u64)> {
    let trimmed = raw.trim();
    let (session, seq) = trimmed.rsplit_once(':')?;
    if session.is_empty() {
        return None;
    }
    let seq: u64 = seq.parse().ok()?;
    Some((session.to_string(), seq))
}
