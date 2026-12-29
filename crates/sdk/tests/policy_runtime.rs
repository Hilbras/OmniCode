//! Runtime policy gate tests (spec 0051b): `tool.use` denies refuse calls,
//! allows never turn an ask into an allow, and skill/websearch gates filter
//! the prompt surface.

mod policy_support;

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use omnicode_sdk::Harness;
use omnicode_sdk::approvals::{ApprovalRequest, ApprovalResponse};
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::policy_gate::web_search_port;
use omnicode_sdk::tools::{WebSearchPort, WebSearchRequest, WebSearchResponse, WebSearchResult};
use policy_support::{harness, serve, sse_text, sse_tool, write_config, write_skill};

const KEY_ENV: &str = "OMNICODE_SDK_POLICY_KEY";

#[test]
fn tool_use_deny_refuses_without_approval_and_allow_never_grants_permission() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var(KEY_ENV, "sk-policy") };

    let (base, _requests) = serve(vec![
        sse_tool(
            "c1",
            "Bash",
            serde_json::json!({"command": "printf allowed-ok"}),
        ),
        sse_tool(
            "c2",
            "Bash",
            serde_json::json!({"command": "rm -rf /tmp/omnicode-policy-test"}),
        ),
        sse_text("done"),
    ]);
    let extra = r#"
[policy]
statements = [
  { effect = "allow", action = "tool.use", resource = "shell:*" },
  { effect = "deny", action = "tool.use", resource = "shell:rm *" }
]
"#;
    // auto: Bash asks for approval; the allow statement must not grant it.
    write_config(&home, &base, "auto", extra);
    let harness = harness(&home, &work);
    let handle = harness.create_session("tool policy").unwrap();
    let asked = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = asked.clone();
    handle.set_approval_handler(Arc::new(move |req: ApprovalRequest| {
        sink.lock().unwrap().push(req.tool_name.clone());
        ApprovalResponse::allow()
    }));
    let turn = handle.prompt("run both commands").unwrap();

    // The allow rule did not bypass approval for the allowed command.
    assert_eq!(
        asked.lock().unwrap().as_slice(),
        &["Bash".to_string()],
        "allow statement turned an ask into an allow: {:?}",
        turn.events
    );
    let results: Vec<_> = turn
        .events
        .iter()
        .filter(|event| event.kind == "tool_result")
        .collect();
    assert_eq!(results.len(), 2, "{:?}", turn.events);
    let allowed = results
        .iter()
        .find(|event| event.payload["call_id"] == "c1")
        .unwrap();
    assert_eq!(allowed.payload["is_error"], false, "{:?}", allowed);
    assert!(
        allowed.payload["output"]
            .as_str()
            .unwrap()
            .contains("allowed-ok"),
        "{:?}",
        allowed
    );
    let denied = results
        .iter()
        .find(|event| event.payload["call_id"] == "c2")
        .unwrap();
    assert_eq!(denied.payload["is_error"], true, "{:?}", denied);
    assert!(
        denied.payload["output"]
            .as_str()
            .unwrap()
            .contains("denied by configuration policy"),
        "{:?}",
        denied
    );
}

struct FakeSearch {
    calls: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl WebSearchPort for FakeSearch {
    fn provider_id(&self) -> Option<&str> {
        Some("fake-host")
    }

    async fn search(&self, request: WebSearchRequest) -> Result<WebSearchResponse, String> {
        self.calls.lock().unwrap().push(request.query);
        Ok(WebSearchResponse {
            provider: "fake-host".into(),
            results: vec![WebSearchResult {
                title: "Rust".into(),
                url: "https://rust-lang.org".into(),
                snippet: "Systems language".into(),
                source: None,
                published: None,
            }],
        })
    }
}

#[test]
fn skill_and_websearch_gates_filter_the_prompt_surface() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var(KEY_ENV, "sk-policy") };
    let skills = work.join(".omnicode/skills");
    write_skill(&skills, "keepskill", "Keep this skill");
    write_skill(&skills, "dropskill", "Drop this skill");

    let (base, requests) = serve(vec![sse_text("done")]);
    let extra = r#"
[policy]
statements = [
  { effect = "deny", action = "skill.use", resource = "dropskill" },
  { effect = "deny", action = "websearch.use", resource = "fake-host" }
]
"#;
    write_config(&home, &base, "yolo", extra);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let options = HarnessOptions::new(&home)
        .with_cwd(&work)
        .with_web_search(Arc::new(FakeSearch {
            calls: calls.clone(),
        }));
    let harness = Harness::with_options(options).unwrap();
    let handle = harness.create_session("surface policy").unwrap();
    handle.prompt("hello").unwrap();

    let body = requests.lock().unwrap()[0].clone();
    assert!(body.contains("keepskill"), "{body}");
    assert!(!body.contains("dropskill"), "{body}");
    let request: serde_json::Value = serde_json::from_str(&body).unwrap();
    let names: Vec<&str> = request["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["function"]["name"].as_str().or(tool["name"].as_str()))
        .collect();
    assert!(names.contains(&"Skill"), "{names:?}");
    assert!(!names.contains(&"WebSearch"), "{names:?}");
    assert!(calls.lock().unwrap().is_empty());
}

#[test]
fn web_search_port_rejects_denied_reported_provider() {
    struct Unlabelled {
        calls: Arc<Mutex<usize>>,
    }
    #[async_trait]
    impl WebSearchPort for Unlabelled {
        async fn search(&self, _request: WebSearchRequest) -> Result<WebSearchResponse, String> {
            *self.calls.lock().unwrap() += 1;
            Ok(WebSearchResponse {
                provider: "blocked-search".into(),
                results: Vec::new(),
            })
        }
    }
    let calls = Arc::new(Mutex::new(0));
    let config = omnicode_config::parse_toml(
        "[policy]\nstatements = [{ effect = \"deny\", action = \"websearch.use\", resource = \"blocked-search\" }]\n",
    )
    .unwrap();
    assert!(omnicode_sdk::policy_gate::PolicyGate::from_config(&config).websearch_use("host"));
    let port = web_search_port(
        &config,
        Some(Arc::new(Unlabelled {
            calls: calls.clone(),
        })),
    )
    .unwrap();
    let result =
        omnicode_sdk::runtime::block_on(port.search(WebSearchRequest { query: "x".into() }));
    let err = result.unwrap_err();
    assert!(err.contains("denied by configuration policy"), "{err}");
    assert_eq!(*calls.lock().unwrap(), 1);
}
