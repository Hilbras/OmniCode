//! Search limits (bounded extraction, snippets, pagination and large scans).

/// Maximum characters of one tool result indexed for search.
pub const SEARCH_MAX_TOOL_OUTPUT_CHARS: usize = 8_000;
/// Maximum query length accepted by the search layer.
pub const SEARCH_MAX_QUERY_CHARS: usize = 512;
/// Default page size for search results.
pub const SEARCH_DEFAULT_LIMIT: usize = 20;
/// Largest page size a caller may request.
pub const SEARCH_MAX_LIMIT: usize = 100;
/// Approximate snippet window in characters (before/after context).
pub const SEARCH_SNIPPET_CHARS: usize = 240;
/// Document count above which global scans run in a worker thread.
pub const SEARCH_LARGE_SCAN_DOCS: usize = 5_000;
/// Document count above which a result is reported incomplete.
pub const SEARCH_MAX_SCAN_DOCS: usize = 50_000;
/// Wall-clock budget for a large scan worker (milliseconds).
pub const SEARCH_TIME_BUDGET_MS: u64 = 2_000;
/// Highlight markers inserted into snippets around matched terms.
pub const SEARCH_SNIPPET_OPEN: &str = "[[";
pub const SEARCH_SNIPPET_CLOSE: &str = "]]";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_are_pinned() {
        assert_eq!(SEARCH_MAX_TOOL_OUTPUT_CHARS, 8_000);
        assert_eq!(SEARCH_DEFAULT_LIMIT, 20);
        assert_eq!(SEARCH_MAX_LIMIT, 100);
        const { assert!(SEARCH_LARGE_SCAN_DOCS < SEARCH_MAX_SCAN_DOCS) };
        assert_eq!(SEARCH_SNIPPET_OPEN, "[[");
        assert_eq!(SEARCH_SNIPPET_CLOSE, "]]");
    }
}
