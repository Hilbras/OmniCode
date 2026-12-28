//! SDK host-provided network tools and context budget wiring (spec 0021f).

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_tools::{
    FetchUrlPort, FetchUrlRequest, FetchUrlResponse, WebSearchPort, WebSearchRequest,
    WebSearchResponse, WebSearchResult,
};

fn config(home: &std::path::Path, base_url: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"
context_window = 200000

[permissions]
mode = "yolo"

[providers.local]
base_url = "{base_url}"
auth = "bearer"
api_key_env = "OMNICODE_SDK_HOSTTOOLS_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

struct Server {
    url: String,
    requests: Arc<Mutex<Vec<serde_json::Value>>>,
}

fn serve(responses: Vec<String>) -> Server {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = Arc::new(Mutex::new(responses));
    let requests = Arc::new(Mutex::new(Vec::new()));
    let captured = requests.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let queue = queue.clone();
            let captured = captured.clone();
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut end = None;
                let mut total = 0usize;
                while let Ok(n) = stream.read(&mut chunk) {
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&chunk[..n]);
                    if end.is_none() {
                        end = buf.windows(4).position(|w| w == b"\r\n\r\n").map(|p| p + 4);
                    }
                    if let Some(e) = end {
                        let head = String::from_utf8_lossy(&buf[..e]).to_ascii_lowercase();
                        let cl = head
                            .lines()
                            .find_map(|l| {
                                l.strip_prefix("content-length:")
                                    .map(|v| v.trim().parse::<usize>().unwrap_or(0))
                            })
                            .unwrap_or(0);
                        total = e + cl;
                        if buf.len() >= total {
                            break;
                        }
                    }
                }
                if let Some(e) = end
                    && buf.len() >= total
                    && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&buf[e..total])
                {
                    captured.lock().unwrap().push(value);
                }
                let body = {
                    let mut q = queue.lock().unwrap();
                    if q.is_empty() {
                        String::new()
                    } else {
                        q.remove(0)
                    }
                };
                let response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n{body}"
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            });
        }
    });
    Server {
        url: format!("http://{addr}"),
        requests,
    }
}

fn sse(chunks: &[serde_json::Value]) -> String {
    let mut body = String::new();
    for c in chunks {
        body.push_str(&format!("data: {c}\n\n"));
    }
    body.push_str("data: [DONE]\n\n");
    body
}

fn text_step(text: &str) -> String {
    sse(&[
        serde_json::json!({"choices":[{"delta":{"content":text}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

fn tool_call_step(id: &str, name: &str, args: serde_json::Value) -> String {
    sse(&[
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments":args.to_string()}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

fn tool_names(request: &serde_json::Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| {
                    tool.get("function")
                        .and_then(|f| f.get("name"))
                        .or_else(|| tool.get("name"))
                        .and_then(|n| n.as_str())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

struct FakeSearch {
    seen: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl WebSearchPort for FakeSearch {
    async fn search(&self, request: WebSearchRequest) -> Result<WebSearchResponse, String> {
        self.seen.lock().unwrap().push(request.query);
        Ok(WebSearchResponse {
            provider: "fake-host".into(),
            results: vec![WebSearchResult {
                title: "Rust".into(),
                url: "https://rust-lang.org".into(),
                snippet: "Systems language".into(),
                source: Some("rust-lang.org".into()),
                published: None,
            }],
        })
    }
}

struct FakeFetch {
    seen: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl FetchUrlPort for FakeFetch {
    async fn fetch(&self, request: FetchUrlRequest) -> Result<FetchUrlResponse, String> {
        self.seen.lock().unwrap().push(request.url.clone());
        Ok(FetchUrlResponse {
            url: request.url,
            status: 200,
            content_type: Some("text/plain".into()),
            text: "fetched body".into(),
            extracted: false,
            truncated: false,
        })
    }
}

#[test]
fn absent_host_tools_are_not_listed_and_context_tools_report_window() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_HOSTTOOLS_KEY", "sk-host") };
    let server = serve(vec![
        tool_call_step("g1", "GetContextRemaining", serde_json::json!({})),
        text_step("done"),
    ]);
    config(&home, &server.url);
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("no host tools").unwrap();
    let turn = handle.prompt("check budget").unwrap();
    let result = turn
        .events
        .iter()
        .find(|e| e.kind == "tool_result" && e.payload["call_id"] == "g1")
        .expect("GetContextRemaining result");
    assert_eq!(result.payload["is_error"], false, "{}", result.payload);
    let output = result.payload["output"].as_str().unwrap();
    assert!(output.contains("context_window: 200000"), "{output}");
    assert!(output.contains("remaining_tokens:"), "{output}");
    assert!(output.contains("breakdown:"), "{output}");
    let requests = server.requests.lock().unwrap();
    let names = tool_names(&requests[0]);
    assert!(!names.contains(&"WebSearch".to_string()), "{names:?}");
    assert!(!names.contains(&"FetchURL".to_string()), "{names:?}");
    assert!(
        names.contains(&"GetContextRemaining".to_string()),
        "{names:?}"
    );
    assert!(names.contains(&"Read".to_string()), "{names:?}");
}

#[test]
fn host_ports_enable_tools_and_execute_through_them() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_HOSTTOOLS_KEY", "sk-host") };
    let server = serve(vec![
        tool_call_step("s1", "WebSearch", serde_json::json!({"query": "rust"})),
        tool_call_step(
            "f1",
            "FetchURL",
            serde_json::json!({"url": "https://example.com/page"}),
        ),
        text_step("done"),
    ]);
    config(&home, &server.url);
    let searches = Arc::new(Mutex::new(Vec::new()));
    let fetches = Arc::new(Mutex::new(Vec::new()));
    let options = HarnessOptions::new(&home)
        .with_cwd(&work)
        .with_web_search(Arc::new(FakeSearch {
            seen: searches.clone(),
        }))
        .with_fetch_url(Arc::new(FakeFetch {
            seen: fetches.clone(),
        }));
    let harness = Harness::with_options(options).unwrap();
    let handle = harness.create_session("host tools").unwrap();
    let turn = handle.prompt("search and fetch").unwrap();
    let results: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(results.len(), 2, "{:?}", turn.events);
    let search = results
        .iter()
        .find(|e| e.payload["call_id"] == "s1")
        .unwrap();
    assert_eq!(search.payload["is_error"], false, "{}", search.payload);
    let search_out = search.payload["output"].as_str().unwrap();
    assert!(search_out.contains("provider: fake-host"), "{search_out}");
    assert!(search_out.contains("https://rust-lang.org"), "{search_out}");
    let fetch = results
        .iter()
        .find(|e| e.payload["call_id"] == "f1")
        .unwrap();
    assert_eq!(fetch.payload["is_error"], false, "{}", fetch.payload);
    let fetch_out = fetch.payload["output"].as_str().unwrap();
    assert!(
        fetch_out.contains("full response body verbatim"),
        "{fetch_out}"
    );
    assert!(fetch_out.contains("fetched body"), "{fetch_out}");
    assert_eq!(searches.lock().unwrap().as_slice(), ["rust"]);
    assert_eq!(
        fetches.lock().unwrap().as_slice(),
        ["https://example.com/page"]
    );
    let requests = server.requests.lock().unwrap();
    let names = tool_names(&requests[0]);
    assert!(names.contains(&"WebSearch".to_string()), "{names:?}");
    assert!(names.contains(&"FetchURL".to_string()), "{names:?}");
}
