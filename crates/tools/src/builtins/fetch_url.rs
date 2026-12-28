//! `FetchURL` — fetch a URL through the host-injected fetcher and present
//! extracted text or verbatim content (spec 0021f).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::contract::{SideEffect, Tool, ToolContext, ToolMeta, ToolResult};
use crate::limits::FETCH_URL_MAX_CHARS;
use crate::ports::FetchUrlRequest;
use crate::registry::Registry;

pub const DESCRIPTION: &str = "Fetch content from a URL. The content is returned either as the main text extracted from \
the page, or as the full response body verbatim; a note at the top of the result states which of the two you received, \
so you can judge how complete it is. Use this when you need to read a specific web page.\n\n\
Only fully-formed public `http`/`https` URLs are supported; other schemes and private or loopback addresses are not \
fetched. Very large pages may be truncated or refused. The fetch carries no login or session for the target site, so \
pages behind authentication return a login page or an error instead of the real content.";

pub const EXTRACTED_NOTE: &str = "Note: extracted main text (HTML was converted to plain text).";
pub const VERBATIM_NOTE: &str = "Note: full response body verbatim.";

pub struct FetchUrlTool {
    meta: ToolMeta,
}

impl FetchUrlTool {
    pub fn new() -> Self {
        let mut meta = ToolMeta::new(
            "FetchURL",
            DESCRIPTION,
            json!({
                "type": "object",
                "properties": {
                    "url": {"type": "string", "description": "The URL to fetch content from."}
                },
                "required": ["url"]
            }),
        );
        meta.aliases = vec!["fetch_url".into(), "fetchurl".into()];
        meta.side_effect = SideEffect::External;
        meta.concurrent_safe = true;
        meta.max_output_bytes = Some(FETCH_URL_MAX_CHARS + 8 * 1024);
        Self { meta }
    }
}

pub fn register(registry: &mut Registry) {
    registry.register(std::sync::Arc::new(FetchUrlTool::new()));
}

/// Validate that a URL is a fully-formed public http/https URL shape.
pub fn validate_url(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed != raw {
        return Err("URL must not contain leading or trailing whitespace.".into());
    }
    let rest = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .ok_or_else(|| "only fully-formed http and https URLs are supported.".to_string())?;
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() || host.starts_with(':') {
        return Err(format!("URL has no host: {raw}"));
    }
    if raw.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("URL must not contain whitespace or control characters.".into());
    }
    if let Some((userinfo, _)) = host.rsplit_once('@')
        && !userinfo.is_empty()
    {
        return Err("URL must not embed credentials.".into());
    }
    Ok(())
}

#[async_trait]
impl Tool for FetchUrlTool {
    fn meta(&self) -> &ToolMeta {
        &self.meta
    }

    async fn execute(&self, args: Value, ctx: &ToolContext) -> ToolResult {
        let Some(raw) = args.get("url").and_then(|v| v.as_str()) else {
            return ToolResult::err("missing 'url'");
        };
        if let Err(e) = validate_url(raw) {
            return ToolResult::err(e);
        }
        let Some(port) = &ctx.fetch_url_port else {
            return ToolResult::err(
                "fetch URL is not available (no host fetch provider configured).",
            );
        };
        let response = match port
            .fetch(FetchUrlRequest {
                url: raw.to_string(),
            })
            .await
        {
            Ok(response) => response,
            Err(e) => return ToolResult::err(format!("fetch failed: {e}")),
        };
        let note = if response.extracted {
            EXTRACTED_NOTE
        } else {
            VERBATIM_NOTE
        };
        let mut out = format!(
            "{note}\nurl: {}\nstatus: {}\n",
            response.url, response.status
        );
        if let Some(content_type) = &response.content_type {
            out.push_str(&format!("content_type: {content_type}\n"));
        }
        out.push('\n');
        out.push_str(&response.text);
        if response.truncated {
            out.push_str("\n[truncated]");
        }
        let mut result = ToolResult::ok(out);
        result.truncated = response.truncated;
        result.metadata = Some(json!({
            "url": response.url,
            "status": response.status,
            "extracted": response.extracted,
            "truncated": response.truncated,
            "chars": response.text.chars().count(),
        }));
        result
    }
}

/// Tiny HTML → plain-text extractor: drops script/style/comments, turns block
/// tags and `<br>` into newlines, strips remaining tags and decodes common
/// entities.
pub fn html_to_text(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut cursor = 0usize;
    while cursor < html.len() {
        let Some(offset) = html[cursor..].find('<') else {
            push_text(&mut out, &html[cursor..]);
            break;
        };
        if offset > 0 {
            push_text(&mut out, &html[cursor..cursor + offset]);
            cursor += offset;
        }
        let rest_lower = &lower[cursor..];
        if rest_lower.starts_with("<!--") {
            if let Some(end) = lower[cursor..].find("-->") {
                cursor += end + 3;
                continue;
            }
            break;
        }
        if rest_lower.starts_with("<script") || rest_lower.starts_with("<style") {
            let tag = if rest_lower.starts_with("<script") {
                "</script"
            } else {
                "</style"
            };
            if let Some(end) = lower[cursor..].find(tag) {
                let after = cursor + end;
                if let Some(gt) = lower[after..].find('>') {
                    cursor = after + gt + 1;
                    continue;
                }
            }
            break;
        }
        let Some(gt) = html[cursor..].find('>') else {
            break;
        };
        let inner = &lower[cursor + 1..cursor + gt];
        let name = inner
            .trim_start_matches('/')
            .trim_start()
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or("");
        if matches!(
            name,
            "br" | "hr"
                | "p"
                | "div"
                | "li"
                | "ul"
                | "ol"
                | "h1"
                | "h2"
                | "h3"
                | "h4"
                | "h5"
                | "h6"
                | "tr"
                | "table"
                | "section"
                | "article"
                | "header"
                | "footer"
                | "pre"
                | "blockquote"
        ) {
            out.push('\n');
        } else if matches!(name, "td" | "th") {
            out.push(' ');
        }
        cursor += gt + 1;
    }
    let mut lines = Vec::new();
    for line in out.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() && lines.last().is_none_or(|last: &String| last.is_empty()) {
            continue;
        }
        lines.push(trimmed.to_string());
    }
    while lines.last().is_some_and(|last| last.is_empty()) {
        lines.pop();
    }
    lines.join("\n")
}

fn push_text(out: &mut String, raw: &str) {
    let decoded = decode_entities(raw);
    out.push_str(&decoded);
}

fn decode_entities(raw: &str) -> String {
    raw.replace("&nbsp;", " ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&#x27;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_urls_and_extracts_html_text() {
        assert!(validate_url("https://example.com/a?b=1").is_ok());
        assert!(validate_url("http://localhost:8080/x").is_ok());
        assert!(validate_url("ftp://example.com").is_err());
        assert!(validate_url("https:///nohost").is_err());
        assert!(validate_url("https://user:pass@example.com").is_err());
        assert!(validate_url(" https://example.com").is_err());
        let html = "<html><head><style>.x{color:red}</style><script>alert('no')</script></head>\
<body><h1>Title &amp; More</h1><p>Hello &lt;world&gt;.</p><!-- comment -->\
<p>Second<br>line</p></body></html>";
        let text = html_to_text(html);
        assert!(text.contains("Title & More"), "{text}");
        assert!(text.contains("Hello <world>."), "{text}");
        assert!(text.contains("Second\nline"), "{text}");
        assert!(!text.contains("alert"), "{text}");
        assert!(!text.contains("color:red"), "{text}");
        assert!(!text.contains("comment"), "{text}");
        assert!(!text.contains("<p>") && !text.contains("<body"), "{text}");
    }
}
