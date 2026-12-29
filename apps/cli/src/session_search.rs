//! `omnicode session search` — CLI wrapper over the shared SDK/kernel search
//! layer (spec 0023b).

use omnicode_sdk::{SearchKind, SearchLimits, SearchQuery, SessionStore};

/// Parsed CLI flags for `session search`.
pub struct SearchArgs {
    pub query: String,
    pub limit: usize,
    pub offset: usize,
    pub session: Option<String>,
    pub project: Option<String>,
    pub kind: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
}

/// Run the search and print one hit per line (`session\tseq\trole\tkind\tsnippet`).
pub fn run(store: &SessionStore, args: SearchArgs) -> Result<(), String> {
    let kind = match args
        .kind
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        Some(raw) => Some(
            SearchKind::parse(raw)
                .ok_or_else(|| format!("invalid --kind '{raw}' (use user, assistant or tool)"))?,
        ),
        None => None,
    };
    let query = SearchQuery {
        text: args.query,
        session_id: args.session,
        agent_id: None,
        project: args.project,
        kind,
        since_ms: parse_bound(args.since.as_deref(), "since")?,
        until_ms: parse_bound(args.until.as_deref(), "until")?,
        offset: args.offset,
        limit: args.limit,
    };
    let page = omnicode_sdk::search::search_store(store, &query, SearchLimits::default())
        .map_err(|error| error.message)?;
    for hit in &page.hits {
        println!(
            "{}\t{}\t{}\t{}\t{}",
            hit.session_id,
            hit.seq,
            hit.role.as_str(),
            hit.kind,
            hit.snippet
        );
    }
    if !page.complete {
        eprintln!(
            "partial results: {}",
            page.reason.as_deref().unwrap_or("unknown reason")
        );
    }
    if page.has_more {
        eprintln!(
            "more results: rerun with --offset {}",
            page.offset + page.limit
        );
    }
    Ok(())
}

fn parse_bound(raw: Option<&str>, name: &str) -> Result<Option<i64>, String> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    omnicode_sdk::search::parse_time_bound(raw)
        .map(Some)
        .ok_or_else(|| format!("invalid --{name} '{raw}'"))
}
