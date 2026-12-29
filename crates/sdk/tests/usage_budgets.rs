//! Session/agent budget enforcement and NewContextWindow flow (spec 0023e).

mod compaction_support;

use compaction_support::{MockResponse, serve, sse_text};
use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;
use serde_json::{Value, json};

fn sse_text_usage(text: &str, input: u64, output: u64) -> String {
    let mut body = String::new();
    body.push_str(&format!(
        "data: {}\n\n",
        json!({"choices": [{"delta": {"content": text}}]})
    ));
    body.push_str(&format!(
        "data: {}\n\n",
        json!({
            "choices": [{"delta": {}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": input, "completion_tokens": output},
        })
    ));
    body.push_str("data: [DONE]\n\n");
    body
}

fn tool_call_step(id: &str, name: &str, args: Value) -> String {
    let mut body = String::new();
    body.push_str(&format!(
        "data: {}\n\n",
        json!({"choices": [{"delta": {"tool_calls": [{
            "index": 0, "id": id,
            "function": {"name": name, "arguments": args.to_string()},
        }]}}]})
    ));
    body.push_str(&format!(
        "data: {}\n\n",
        json!({
            "choices": [{"delta": {}, "finish_reason": "tool_calls"}],
            "usage": {"prompt_tokens": 5, "completion_tokens": 2},
        })
    ));
    body.push_str("data: [DONE]\n\n");
    body
}

fn harness_in(dir: &tempfile::TempDir, base: &str, budget_toml: &str) -> Harness {
    let home = dir.path().join("home");
    let work = dir.path().join("work");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::create_dir_all(&work).unwrap();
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
base_url = "{base}/v1"
auth = "bearer"
api_key_env = "OMNICODE_SDK_BUDGET_KEY"
models = ["test-model"]
allow_private_network = true
{budget_toml}
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_BUDGET_KEY", "sk-budget") };
    Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap()
}

#[test]
fn budget_stops_second_prompt_on_turn_limit() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = serve(vec![MockResponse::Sse(sse_text("first"))]);
    let harness = harness_in(&dir, &base, "[budgets.session]\nmax_turns = 1\n");
    let handle = harness.create_session("turn limit").unwrap();
    let first = handle.prompt("one").unwrap();
    assert!(first.events.iter().any(|e| e.kind == "assistant_message"));
    assert_eq!(requests.lock().unwrap().len(), 1);

    let second = handle.prompt("two").unwrap();
    assert!(
        !second.events.iter().any(|e| e.kind == "assistant_message"),
        "blocked turn must not call the model"
    );
    let hit = second
        .events
        .iter()
        .find(|e| e.kind == "budget_reached")
        .expect("budget_reached event");
    assert_eq!(hit.payload["scope"], "session");
    assert_eq!(hit.payload["limit"], "turns");
    assert_eq!(hit.payload["used"], 1);
    assert_eq!(hit.payload["limit_value"], 1);
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[test]
fn budget_stops_second_prompt_on_session_token_limit() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = serve(vec![MockResponse::Sse(sse_text("first"))]);
    let harness = harness_in(&dir, &base, "[budgets.session]\nmax_tokens = 10\n");
    let handle = harness.create_session("session tokens").unwrap();
    let first = handle.prompt("one").unwrap();
    assert!(first.events.iter().any(|e| e.kind == "assistant_message"));
    assert_eq!(requests.lock().unwrap().len(), 1);

    let second = handle.prompt("two").unwrap();
    let hit = second
        .events
        .iter()
        .find(|e| e.kind == "budget_reached")
        .expect("budget_reached event");
    assert_eq!(hit.payload["scope"], "session");
    assert_eq!(hit.payload["limit"], "tokens");
    assert_eq!(hit.payload["used"], 15);
    assert_eq!(hit.payload["limit_value"], 10);
    assert_eq!(requests.lock().unwrap().len(), 1);
}

#[test]
fn agent_token_budget_stops_mid_turn() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = serve(vec![MockResponse::Sse(sse_text_usage("answer", 40, 20))]);
    let harness = harness_in(&dir, &base, "[budgets.agent]\nmax_tokens = 50\n");
    let handle = harness.create_session("agent tokens").unwrap();
    let turn = handle.prompt("go").unwrap();
    assert_eq!(requests.lock().unwrap().len(), 1);
    assert!(
        turn.events.iter().any(|e| e.kind == "assistant_message"),
        "response recorded before budget stop"
    );
    let hit = turn
        .events
        .iter()
        .find(|e| e.kind == "budget_reached")
        .expect("budget_reached event");
    assert_eq!(hit.payload["scope"], "agent");
    assert_eq!(hit.payload["limit"], "tokens");
    assert_eq!(hit.payload["used"], 60);
    assert_eq!(hit.payload["limit_value"], 50);
    let note = turn
        .events
        .iter()
        .rev()
        .find(|e| e.kind == "note" && e.payload.get("turn_outcome").is_some())
        .expect("settlement note");
    assert_eq!(note.payload["turn_outcome"], "budget_reached");
}

#[test]
fn new_context_window_compacts_at_turn_end_and_starts_fresh_segment() {
    let dir = tempfile::tempdir().unwrap();
    let (base, requests) = serve(vec![
        MockResponse::Sse(tool_call_step(
            "n1",
            "NewContextWindow",
            json!({"instruction": "keep file paths"}),
        )),
        MockResponse::Sse(sse_text("done")),
        MockResponse::Sse(sse_text("## Objective\n- fresh window summary")),
        MockResponse::Sse(sse_text("second answer")),
    ]);
    let harness = harness_in(&dir, &base, "");
    let handle = harness.create_session("new window").unwrap();
    let first = handle.prompt("start work").unwrap();
    assert!(
        first
            .events
            .iter()
            .any(|e| e.kind == "new_context_window_requested"
                && e.payload["instruction"] == "keep file paths"),
        "request event"
    );
    let started = first
        .events
        .iter()
        .find(|e| e.kind == "compaction_started")
        .expect("compaction started");
    assert_eq!(started.payload["source"], "new_context_window");
    let applied = first
        .events
        .iter()
        .find(|e| e.kind == "compaction_applied")
        .expect("compaction applied");
    assert_eq!(applied.payload["source"], "new_context_window");
    assert_eq!(applied.payload["instruction"], "keep file paths");
    assert!(
        applied.payload["summary"]
            .as_str()
            .is_some_and(|s| s.contains("fresh window summary")),
        "{}",
        applied.payload
    );
    let history = omnicode_sdk::runtime::history_from_events(&handle.events().unwrap());
    assert!(
        history
            .iter()
            .any(|m| m.text().contains("fresh window summary")),
        "fresh history starts from the summary: {history:?}"
    );
    // Second prompt sends the fresh summary context, not the pre-switch turn.
    handle.prompt("next").unwrap();
    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 4, "3 first-turn calls + 1 second-prompt call");
    assert!(
        reqs[3].contains("fresh window summary"),
        "second prompt request carries the summary"
    );
    assert!(reqs[2].contains("keep file paths"), "instruction forwarded");
}
