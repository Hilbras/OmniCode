//! WebSearch, FetchURL and context budget tool tests (spec 0021f).

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use omnicode_tools::builtins::{self, html_to_text};
use omnicode_tools::contract::{CallRequest, ToolContext};
use omnicode_tools::ports::{
    FetchUrlPort, FetchUrlRequest, FetchUrlResponse, WebSearchPort, WebSearchRequest,
    WebSearchResponse, WebSearchResult,
};
use omnicode_tools::{Registry, Scheduler};
use serde_json::{Value, json};

fn registry(web_search: bool, fetch_url: bool) -> Arc<Registry> {
    let mut reg = builtins::registry();
    builtins::register_host_tools(&mut reg, web_search, fetch_url);
    Arc::new(reg)
}

async fn run(
    sched: &Scheduler,
    reg: &Arc<Registry>,
    ctx: &ToolContext,
    name: &str,
    args: Value,
) -> omnicode_tools::ToolResult {
    sched
        .run_one(
            reg,
            &CallRequest {
                call_id: "c".into(),
                name: name.into(),
                args,
            },
            ctx,
        )
        .await
}

struct FakeSearch {
    seen: Arc<Mutex<Vec<String>>>,
    response: Result<WebSearchResponse, String>,
}

#[async_trait]
impl WebSearchPort for FakeSearch {
    async fn search(&self, request: WebSearchRequest) -> Result<WebSearchResponse, String> {
        self.seen.lock().unwrap().push(request.query);
        self.response.clone()
    }
}

struct FakeFetch {
    seen: Arc<Mutex<Vec<String>>>,
    response: Result<FetchUrlResponse, String>,
}

#[async_trait]
impl FetchUrlPort for FakeFetch {
    async fn fetch(&self, request: FetchUrlRequest) -> Result<FetchUrlResponse, String> {
        self.seen.lock().unwrap().push(request.url);
        self.response.clone()
    }
}

#[tokio::test]
async fn host_tools_are_registered_only_when_host_provides_ports() {
    let none = registry(false, false);
    assert!(none.resolve("WebSearch").is_none());
    assert!(none.resolve("FetchURL").is_none());
    let fetch_only = registry(false, true);
    assert!(fetch_only.resolve("WebSearch").is_none());
    assert!(fetch_only.resolve("FetchURL").is_some());
    let both = registry(true, true);
    assert!(both.resolve("WebSearch").is_some());
    assert!(both.resolve("FetchURL").is_some());
    // Context tools are always registered.
    for reg in [&none, &fetch_only, &both] {
        assert!(reg.resolve("GetContextRemaining").is_some());
        assert!(reg.resolve("NewContextWindow").is_some());
    }
}

#[tokio::test]
async fn web_search_formats_results_and_validates() {
    let dir = tempfile::tempdir().unwrap();
    let sched = Scheduler::new();
    let reg = registry(true, false);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let ctx = ToolContext::new(dir.path()).with_web_search_port(Arc::new(FakeSearch {
        seen: seen.clone(),
        response: Ok(WebSearchResponse {
            provider: "fake-search".into(),
            results: vec![
                WebSearchResult {
                    title: "Rust Language".into(),
                    url: "https://rust-lang.org".into(),
                    snippet: "A language for reliable software.\nFast too.".into(),
                    source: Some("rust-lang.org".into()),
                    published: Some("2026-01-02".into()),
                },
                WebSearchResult {
                    title: "Second".into(),
                    url: "https://example.com/second".into(),
                    snippet: "Snippet".into(),
                    source: None,
                    published: None,
                },
            ],
        }),
    }));

    let res = run(
        &sched,
        &reg,
        &ctx,
        "WebSearch",
        json!({"query": "  rust language  "}),
    )
    .await;
    assert!(!res.is_error, "{}", res.content);
    assert!(
        res.content
            .contains("Search results for \"rust language\" (provider: fake-search):")
    );
    assert!(res.content.contains("1. Rust Language"));
    assert!(res.content.contains("   URL: https://rust-lang.org"));
    assert!(res.content.contains("   Source: rust-lang.org"));
    assert!(res.content.contains("   Published: 2026-01-02"));
    assert!(res.content.contains("   A language for reliable software."));
    assert!(res.content.contains("2. Second"));
    assert_eq!(seen.lock().unwrap().as_slice(), ["rust language"]);
    assert_eq!(res.metadata.unwrap()["results"], 2);

    let empty = run(&sched, &reg, &ctx, "WebSearch", json!({"query": "  "})).await;
    assert!(
        empty.is_error && empty.content.contains("must not be empty"),
        "{}",
        empty.content
    );
    let no_port = run(
        &sched,
        &reg,
        &ToolContext::new(dir.path()),
        "WebSearch",
        json!({"query": "x"}),
    )
    .await;
    assert!(
        no_port.is_error && no_port.content.contains("no host search provider"),
        "{}",
        no_port.content
    );
    let failing = ToolContext::new(dir.path()).with_web_search_port(Arc::new(FakeSearch {
        seen: Arc::new(Mutex::new(Vec::new())),
        response: Err("quota exceeded".into()),
    }));
    let failed = run(&sched, &reg, &failing, "WebSearch", json!({"query": "x"})).await;
    assert!(
        failed.is_error && failed.content.contains("quota exceeded"),
        "{}",
        failed.content
    );
    let no_results = ToolContext::new(dir.path()).with_web_search_port(Arc::new(FakeSearch {
        seen: Arc::new(Mutex::new(Vec::new())),
        response: Ok(WebSearchResponse {
            provider: "fake".into(),
            results: vec![],
        }),
    }));
    let none = run(
        &sched,
        &reg,
        &no_results,
        "WebSearch",
        json!({"query": "x"}),
    )
    .await;
    assert_eq!(none.content, "(no results)");
}

#[tokio::test]
async fn fetch_url_formats_extracted_and_verbatim_with_caps() {
    let dir = tempfile::tempdir().unwrap();
    let sched = Scheduler::new();
    let reg = registry(false, true);
    let seen = Arc::new(Mutex::new(Vec::new()));
    let ctx = ToolContext::new(dir.path()).with_fetch_url_port(Arc::new(FakeFetch {
        seen: seen.clone(),
        response: Ok(FetchUrlResponse {
            url: "https://example.com/a".into(),
            status: 200,
            content_type: Some("text/html".into()),
            text: html_to_text("<h1>Hi</h1><p>Body</p>"),
            extracted: true,
            truncated: true,
        }),
    }));
    let res = run(
        &sched,
        &reg,
        &ctx,
        "FetchURL",
        json!({"url": "https://example.com/a"}),
    )
    .await;
    assert!(!res.is_error, "{}", res.content);
    assert!(
        res.content
            .starts_with("Note: extracted main text (HTML was converted to plain text)."),
        "{}",
        res.content
    );
    assert!(
        res.content.contains("url: https://example.com/a"),
        "{}",
        res.content
    );
    assert!(res.content.contains("status: 200"), "{}", res.content);
    assert!(
        res.content.contains("content_type: text/html"),
        "{}",
        res.content
    );
    assert!(
        res.content.contains("Hi") && res.content.contains("Body"),
        "{}",
        res.content
    );
    assert!(res.content.ends_with("[truncated]"), "{}", res.content);
    assert!(res.truncated);
    assert_eq!(res.metadata.unwrap()["extracted"], true);
    assert_eq!(seen.lock().unwrap().as_slice(), ["https://example.com/a"]);

    let verbatim = ToolContext::new(dir.path()).with_fetch_url_port(Arc::new(FakeFetch {
        seen: Arc::new(Mutex::new(Vec::new())),
        response: Ok(FetchUrlResponse {
            url: "https://example.com/raw.txt".into(),
            status: 201,
            content_type: Some("text/plain".into()),
            text: "plain body".into(),
            extracted: false,
            truncated: false,
        }),
    }));
    let raw = run(
        &sched,
        &reg,
        &verbatim,
        "FetchURL",
        json!({"url": "https://example.com/raw.txt"}),
    )
    .await;
    assert!(
        raw.content
            .starts_with("Note: full response body verbatim."),
        "{}",
        raw.content
    );
    assert!(raw.content.contains("status: 201") && raw.content.contains("plain body"));
    assert!(!raw.truncated);

    for (url, needle) in [
        ("ftp://example.com", "http"),
        ("https:///nohost", "host"),
        ("https://user:pass@example.com", "credentials"),
        (" https://example.com", "whitespace"),
    ] {
        let bad = run(&sched, &reg, &ctx, "FetchURL", json!({"url": url})).await;
        assert!(
            bad.is_error && bad.content.contains(needle),
            "url={url} -> {}",
            bad.content
        );
    }
    let no_port = run(
        &sched,
        &reg,
        &ToolContext::new(dir.path()),
        "FetchURL",
        json!({"url": "https://example.com"}),
    )
    .await;
    assert!(
        no_port.is_error && no_port.content.contains("no host fetch provider"),
        "{}",
        no_port.content
    );
    let failing = ToolContext::new(dir.path()).with_fetch_url_port(Arc::new(FakeFetch {
        seen: Arc::new(Mutex::new(Vec::new())),
        response: Err("blocked by egress policy".into()),
    }));
    let err = run(
        &sched,
        &reg,
        &failing,
        "FetchURL",
        json!({"url": "https://example.com"}),
    )
    .await;
    assert!(
        err.is_error && err.content.contains("blocked by egress policy"),
        "{}",
        err.content
    );
}
