//! `WebSearch` — search through the host-injected provider (spec 0021f).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::ports::WebSearchRequest;
use crate::registry::Registry;

pub const DESCRIPTION: &str = "Search the web for information. Use this when you need up-to-date information from the \
internet.\n\nEach result includes its title, its URL, and a snippet, plus its source site and publication date when \
available. Results are short summaries, not full pages — when a result looks relevant, call the FetchURL tool on its \
URL to read the full page content. Fetch only the few URLs you actually need. Prefer specific queries, and refine the \
query if the results don't contain what you need.\n\nWhen you rely on a result in your answer, cite its source URL so \
the user can verify it.";

pub struct WebSearchTool {
    meta: ToolMeta,
}

impl WebSearchTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "WebSearch",
            DESCRIPTION,
            json!({
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "The query text to search for."}
                },
                "required": ["query"]
            }),
        );
        meta.aliases = vec!["web_search".into(), "websearch".into()];
        meta.read_only = true;
        meta.concurrent_safe = true;
        meta.side_effect = SideEffect::External;
        meta.max_output_bytes = Some(128 * 1024);
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(WebSearchTool::new()));
}

#[async_trait]
impl Tool for WebSearchTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(query) = args.get("query").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'query'");
        };
        let query = query.trim();
        if query.is_empty() {
            return ToolResult::err("query must not be empty.");
        }
        let Some(port) = &ctx.web_search_port else {
            return ToolResult::err(
                "web search is not available (no host search provider configured).",
            );
        };
        let response = match port
            .search(WebSearchRequest {
                query: query.to_string(),
            })
            .await
        {
            Ok(response) => response,
            Err(e) => return ToolResult::err(format!("web search failed: {e}")),
        };
        let provider = if response.provider.trim().is_empty() {
            "host".to_string()
        } else {
            response.provider.trim().to_string()
        };
        let count = response.results.len();
        let mut lines = Vec::new();
        if count == 0 {
            lines.push("(no results)".to_string());
        } else {
            lines.push(format!(
                "Search results for \"{query}\" (provider: {provider}):"
            ));
            for (index, result) in response.results.iter().enumerate() {
                lines.push(format!("{}. {}", index + 1, result.title));
                lines.push(format!("   URL: {}", result.url));
                if let Some(source) = result.source.as_deref().filter(|s| !s.is_empty()) {
                    lines.push(format!("   Source: {source}"));
                }
                if let Some(published) = result.published.as_deref().filter(|s| !s.is_empty()) {
                    lines.push(format!("   Published: {published}"));
                }
                for snippet_line in result.snippet.lines() {
                    let trimmed = snippet_line.trim();
                    if !trimmed.is_empty() {
                        lines.push(format!("   {trimmed}"));
                    }
                }
                lines.push(String::new());
            }
            while lines.last().is_some_and(|line| line.is_empty()) {
                lines.pop();
            }
        }
        let mut out = ToolResult::ok(lines.join("\n"));
        out.metadata = Some(json!({
            "provider": provider,
            "results": count,
        }));
        out
    }
}
