//! SDK search layer tests (spec 0023b): snippets/pagination, empty query,
//! live tail for unindexed open-session events, SearchSessions tool including
//! browse-around, and auxiliary-model summary path.

mod auxiliary_support;

use std::sync::{Arc, Mutex};

use auxiliary_support::{MockResponse, harness_in, serve, sse_text};
use omnicode_sdk::tools::{SearchRequestView, ToolContext};
use omnicode_sdk::{Harness, SearchKind, SearchQuery};
use serde_json::json;

fn tool_ctx(cwd: &std::path::Path, handle: &omnicode_sdk::SessionHandle) -> ToolContext {
    ToolContext::new(cwd).with_search_port(omnicode_sdk::search::search_port(handle))
}

#[test]
fn search_snippets_pagination_filters_and_empty_query() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path().join("home")).unwrap();
    let handle = harness.create_session_in("Search Me", "/proj").unwrap();
    handle
        .append_event(
            "prompt_submitted",
            json!({"text": "find the needle in parser"}),
        )
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({"text": "the needle was a stale token"}),
        )
        .unwrap();
    handle
        .append_event(
            "tool_result",
            json!({"name": "Read", "output": "needle tool output"}),
        )
        .unwrap();
    handle
        .append_event("note", json!({"text": "needle hidden note"}))
        .unwrap();

    let page = handle.search_sessions(&SearchQuery::new("needle")).unwrap();
    assert!(page.complete);
    assert!(page.reason.is_none());
    assert_eq!(page.total, Some(3));
    assert_eq!(page.hits.len(), 3);
    assert_eq!(page.live_tail, 0);
    let roles: Vec<&str> = page.hits.iter().map(|hit| hit.role.as_str()).collect();
    assert!(roles.contains(&"user") && roles.contains(&"assistant") && roles.contains(&"tool"));
    assert!(
        page.hits
            .iter()
            .any(|hit| hit.snippet.contains("[[needle]]"))
    );
    assert!(page.hits.iter().all(|hit| hit.kind != "note"));

    let first = handle
        .search_sessions(&SearchQuery::new("needle").with_window(0, 1))
        .unwrap();
    assert_eq!(first.hits.len(), 1);
    assert_eq!(first.total, Some(3));
    assert!(first.has_more);
    let last = handle
        .search_sessions(&SearchQuery::new("needle").with_window(2, 1))
        .unwrap();
    assert_eq!(last.hits.len(), 1);
    assert!(!last.has_more);

    let assistant = handle
        .search_sessions(&SearchQuery::new("needle").with_kind(SearchKind::Assistant))
        .unwrap();
    assert_eq!(assistant.total, Some(1));
    assert_eq!(assistant.hits[0].role, SearchKind::Assistant);

    let project = handle
        .search_sessions(&SearchQuery::new("needle").with_project("/proj"))
        .unwrap();
    assert_eq!(project.total, Some(3));
    let other = handle
        .search_sessions(&SearchQuery::new("needle").with_project("/other"))
        .unwrap();
    assert_eq!(other.total, Some(0));

    let empty = handle.search_sessions(&SearchQuery::new("  ")).unwrap();
    assert!(empty.complete);
    assert!(empty.hits.is_empty());
    assert_eq!(empty.total, Some(0));
    assert!(empty.reason.is_none());

    let global = harness
        .search_sessions(&SearchQuery::new("needle"))
        .unwrap();
    assert_eq!(global.total, Some(3));
}

#[test]
fn live_tail_merges_unindexed_open_session_events() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let harness = Harness::open(&home).unwrap();
    let handle = harness.create_session("Live Tail").unwrap();
    let id = handle.id();
    handle
        .append_event("prompt_submitted", json!({"text": "zebra indexed prompt"}))
        .unwrap();
    let wire = home
        .join("sessions")
        .join(&id)
        .join("agents")
        .join("main")
        .join("wire.jsonl");
    let log = omnicode_kernel::wire::WireLog::new(&wire);
    let record = log
        .append(omnicode_protocol::EventRecord::new(
            &id,
            "main",
            "assistant_message",
            omnicode_kernel::now_ms() + 10,
            json!({"text": "zebra live unflushed reply"}),
        ))
        .unwrap();
    let page = handle.search_sessions(&SearchQuery::new("zebra")).unwrap();
    assert!(page.complete);
    assert_eq!(page.live_tail, 1);
    assert_eq!(page.total, Some(2));
    assert_eq!(page.hits.len(), 2);
    let tail_id = format!("{id}:{}", record.seq);
    let tail = page
        .hits
        .iter()
        .find(|hit| hit.message_id == tail_id)
        .expect("live tail hit");
    assert_eq!(tail.role, SearchKind::Assistant);
    assert!(tail.snippet.contains("[[zebra]]"));
    // The index itself was not mutated by the read-only tail merge.
    let store = omnicode_sdk::SessionStore::open(&home).unwrap();
    assert_eq!(store.index().search_docs_count().unwrap(), 1);
}

#[test]
fn search_sessions_tool_renders_hits_and_browses_around_message_id() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path().join("home")).unwrap();
    let handle = harness.create_session("Tool Search").unwrap();
    let id = handle.id();
    handle
        .append_event("prompt_submitted", json!({"text": "needle prompt first"}))
        .unwrap();
    handle
        .append_event(
            "assistant_message",
            json!({"text": "needle assistant middle"}),
        )
        .unwrap();
    handle
        .append_event("tool_result", json!({"output": "needle tool last"}))
        .unwrap();

    let registry = omnicode_sdk::tools::builtins::registry();
    let tool = registry
        .resolve("SearchSessions")
        .expect("SearchSessions registered")
        .tool
        .clone();
    let ctx = tool_ctx(dir.path(), &handle);
    let result = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"query": "needle", "limit": 2}), &ctx)
            .await
    });
    assert!(!result.is_error, "{}", result.content);
    assert!(result.content.contains("Search results for \"needle\""));
    assert!(result.content.contains("complete"));
    assert!(result.content.contains(&id));
    let metadata = result.metadata.clone().unwrap();
    assert_eq!(metadata["complete"], true);
    assert_eq!(metadata["hits"], 2);
    assert_eq!(metadata["has_more"], true);

    let full = handle.search_sessions(&SearchQuery::new("needle")).unwrap();
    let target = full
        .hits
        .iter()
        .find(|hit| hit.role == SearchKind::Assistant)
        .expect("assistant hit")
        .message_id
        .clone();
    let around = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"around": target, "window": 1}), &ctx)
            .await
    });
    assert!(!around.is_error, "{}", around.content);
    assert!(around.content.contains("Messages around"));
    assert!(around.content.contains("needle prompt first"));
    assert!(around.content.contains("needle assistant middle"));
    assert!(around.content.contains("needle tool last"));
    assert_eq!(around.metadata.unwrap()["browse"], true);

    let empty = omnicode_sdk::runtime::block_on(async { tool.execute(json!({}), &ctx).await });
    assert!(empty.is_error);
    let bad_kind = omnicode_sdk::runtime::block_on(async {
        tool.execute(json!({"query": "needle", "kind": "bogus"}), &ctx)
            .await
    });
    assert!(bad_kind.is_error);
}

#[test]
fn search_summary_uses_aux_model_when_configured() {
    let dir = tempfile::tempdir().unwrap();
    let (main, _main_reqs) = serve(vec![]);
    let (aux, aux_reqs) = serve(vec![MockResponse::Sse(sse_text(
        "The sessions discuss needle parsing.",
    ))]);
    let harness = harness_in(
        &dir,
        &main,
        &aux,
        "[auxiliary.search_summary]\nprovider = \"aux\"\nmodel = \"aux-small\"\n",
    );
    let handle = harness.create_session("Summary").unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "needle parser issue"}))
        .unwrap();
    handle
        .append_event("assistant_message", json!({"text": "needle parser fixed"}))
        .unwrap();
    let observed = Arc::new(Mutex::new(Vec::new()));
    let sink = observed.clone();
    handle.on_event(move |event| sink.lock().unwrap().push(event));

    let port = omnicode_sdk::search::search_port(&handle);
    let response = port
        .search(SearchRequestView {
            query: "needle".into(),
            summarize: true,
            limit: 5,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(
        response.summary.as_deref(),
        Some("The sessions discuss needle parsing.")
    );
    assert!(response.summary_note.is_none());
    assert_eq!(response.hits.len(), 2);
    let requests = aux_reqs.lock().unwrap();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert!(requests[0].contains("aux-small"), "{}", requests[0]);
    assert!(requests[0].contains("needle"), "{}", requests[0]);
    drop(requests);
    let events = observed.lock().unwrap();
    assert!(events.iter().any(|event| {
        event.kind == omnicode_sdk::PRE_AUXILIARY_CALL
            && event.payload["aux_task"] == "search_summary"
            && event.payload["provider"] == "aux"
    }));
}

#[test]
fn search_summary_reports_unconfigured_route_without_model_call() {
    let dir = tempfile::tempdir().unwrap();
    let harness = Harness::open(dir.path().join("home")).unwrap();
    let handle = harness.create_session("No Summary Route").unwrap();
    handle
        .append_event("prompt_submitted", json!({"text": "needle unconfigured"}))
        .unwrap();
    let port = omnicode_sdk::search::search_port(&handle);
    let response = port
        .search(SearchRequestView {
            query: "needle".into(),
            summarize: true,
            ..Default::default()
        })
        .unwrap();
    assert_eq!(response.hits.len(), 1);
    assert!(response.summary.is_none());
    assert!(
        response
            .summary_note
            .as_deref()
            .unwrap_or("")
            .contains("not configured")
    );
}
