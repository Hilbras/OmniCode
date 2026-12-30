//! Optional LLM-summarized session recall through the `[auxiliary.search_summary]`
//! route (spec 0046a / 0023b). Fail-open: the search hits are always returned;
//! callers surface a note when the summary is unavailable.

use omnicode_config::Config;
use omnicode_providers::{AuxTask, Message, ModelRequest, Provider};

use crate::session::SessionHandle;

const SUMMARY_SYSTEM: &str = "You summarize search results across an AI coding agent's past sessions. \
Reply with a concise, factual synthesis of what the matching sessions say about the query. Cite \
session ids only when they appear in the excerpts, never invent details, and keep it under 160 words.";

const MAX_HITS: usize = 12;
const MAX_PROMPT_CHARS: usize = 6000;

/// Summarize matching session excerpts through the configured auxiliary
/// search-summary route. Returns an error string when no route is configured
/// or every candidate fails; the caller keeps the hits either way.
pub fn summarize(
    handle: &SessionHandle,
    config: &Config,
    query: &str,
    page: &omnicode_kernel::SearchPage,
) -> Result<String, String> {
    let candidates =
        crate::runtime_config::resolve_aux_ladder(config, handle.home(), AuxTask::SearchSummary)
            .map_err(|error| error.message)?;
    if candidates.is_empty() {
        return Err("no search summary route resolved".to_string());
    }
    let prompt = build_prompt(query, page);
    let mut last_error: Option<String> = None;
    for resolved in candidates.into_iter().take(3) {
        let provider = match Provider::new(
            resolved.runtime.provider.clone(),
            resolved.runtime.policy.clone(),
        ) {
            Ok(provider) => provider.with_model_info(resolved.runtime.model_info.clone()),
            Err(error) => {
                last_error = Some(error.to_string());
                continue;
            }
        };
        let request = ModelRequest {
            model: resolved.runtime.model.clone(),
            messages: vec![Message::user(prompt.clone())],
            tools: Vec::new(),
            system: Some(SUMMARY_SYSTEM.to_string()),
            max_tokens: Some(512),
            effort: Some(resolved.runtime.effort.clone()).filter(|effort| !effort.is_empty()),
            tool_choice: None,
        };
        match crate::auxiliary::call_aux(
            handle,
            AuxTask::SearchSummary,
            resolved.kind,
            &resolved.runtime,
            &provider,
            &request,
        ) {
            Ok(response) => {
                let text = response.text.trim().to_string();
                if !text.is_empty() {
                    return Ok(text);
                }
                last_error = Some("the search summary response was empty".to_string());
            }
            Err(error) => last_error = Some(error),
        }
    }
    Err(last_error.unwrap_or_else(|| "search summary unavailable".to_string()))
}

fn build_prompt(query: &str, page: &omnicode_kernel::SearchPage) -> String {
    let total = page
        .total
        .map(|total| total.to_string())
        .unwrap_or_else(|| "unknown".to_string());
    let state = if page.complete {
        "complete search".to_string()
    } else {
        format!(
            "partial search: {}",
            page.reason.as_deref().unwrap_or("truncated")
        )
    };
    let mut out = format!(
        "Search query: {query}\nReturned {} of {total} matches ({state}).\n\nExcerpts:\n",
        page.hits.len()
    );
    let mut used = out.chars().count();
    for (index, hit) in page.hits.iter().take(MAX_HITS).enumerate() {
        let title = hit
            .session_title
            .as_deref()
            .filter(|title| !title.is_empty())
            .map(|title| format!(" ({title})"))
            .unwrap_or_default();
        let line = format!(
            "{}. [{}] {}{title}: {}\n",
            index + 1,
            hit.role.as_str(),
            hit.message_id,
            hit.snippet
        );
        let line_chars = line.chars().count();
        if used + line_chars > MAX_PROMPT_CHARS {
            break;
        }
        used += line_chars;
        out.push_str(&line);
    }
    out.push_str(
        "\nWrite a short, accurate summary of these results for the query. Keep the response plain text.",
    );
    out
}
