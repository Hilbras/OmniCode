//! SDK cron runtime tests: tool wiring, durable events, fire prompt turn and
//! envelope injection (spec 0020d).

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use omnicode_config::Config;
use omnicode_sdk::Harness;
use omnicode_sdk::cron_runtime;
use omnicode_sdk::harness::HarnessOptions;
use omnicode_sdk::tools::ToolContext;
use omnicode_sdk::tools::builtins::registry;
use serde_json::json;

fn config(home: &std::path::Path, base_url: &str, extra: &str) {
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
api_key_env = "OMNICODE_SDK_CRON_KEY"
models = ["test-model"]
allow_private_network = true

[background]
keep_alive_on_exit = false
{extra}
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

fn serve(responses: Vec<String>) -> (String, Arc<Mutex<Vec<serde_json::Value>>>) {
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
    (format!("http://{addr}"), requests)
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
        json!({"choices":[{"delta":{"content":text}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

fn tool_call_step(id: &str, name: &str, args: serde_json::Value) -> String {
    sse(&[
        json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments":args.to_string()}}]}}]}),
        json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":5,"completion_tokens":2}}),
    ])
}

fn tool_names(request: &serde_json::Value) -> Vec<String> {
    request["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|t| {
                    t.get("function")
                        .and_then(|f| f.get("name"))
                        .or_else(|| t.get("name"))
                        .and_then(|n| n.as_str())
                        .map(str::to_string)
                })
                .collect()
        })
        .unwrap_or_default()
}

fn tool_result<'a>(turn: &'a omnicode_sdk::Turn, call_id: &str) -> &'a omnicode_sdk::SdkEvent {
    turn.events
        .iter()
        .find(|e| e.kind == "tool_result" && e.payload["call_id"] == call_id)
        .expect("tool result")
}

#[test]
fn cron_tools_create_list_delete_through_sdk_and_events() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_CRON_KEY", "sk-cron") };
    let (url, requests) = serve(vec![
        tool_call_step(
            "c1",
            "CronCreate",
            json!({"cron": "*/5 * * * *", "prompt": "check build"}),
        ),
        tool_call_step("l1", "CronList", json!({})),
        text_step("scheduled"),
    ]);
    config(&home, &url, "");
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("cron").unwrap();
    let turn = handle.prompt("schedule it").unwrap();
    let created = tool_result(&turn, "c1");
    assert_eq!(created.payload["is_error"], false, "{}", created.payload);
    let create_out = created.payload["output"].as_str().unwrap();
    assert!(
        create_out.contains("humanSchedule: every 5 minutes"),
        "{create_out}"
    );
    assert!(create_out.contains("recurring: true"), "{create_out}");
    assert!(create_out.contains("nextFireAt: "), "{create_out}");
    assert!(!create_out.contains("nextFireAt: null"), "{create_out}");
    let id = create_out
        .lines()
        .find_map(|l| l.strip_prefix("id: "))
        .expect("created id")
        .to_string();
    assert_eq!(id.len(), 8);
    assert!(id.bytes().all(|b| b.is_ascii_hexdigit()));

    let listed = tool_result(&turn, "l1");
    assert_eq!(listed.payload["is_error"], false, "{}", listed.payload);
    let list_out = listed.payload["output"].as_str().unwrap();
    assert!(list_out.starts_with("cron_jobs: 1\n"), "{list_out}");
    assert!(list_out.contains(&format!("id: {id}")), "{list_out}");
    assert!(list_out.contains("prompt: \"check build\""), "{list_out}");
    assert!(list_out.contains("stale: false"), "{list_out}");

    let reqs = requests.lock().unwrap();
    let names = tool_names(&reqs[0]);
    for required in [
        "CronCreate",
        "CronList",
        "CronDelete",
        "AutomationCreate",
        "AutomationList",
        "AutomationPause",
        "AutomationResume",
        "AutomationDelete",
    ] {
        assert!(
            names.contains(&required.to_string()),
            "{required} not in {names:?}"
        );
    }
    drop(reqs);

    // Durable events + port delete/list.
    let events = handle.events().unwrap();
    let created_event = events
        .iter()
        .find(|e| e.kind == "cron_created")
        .expect("cron_created event");
    assert_eq!(created_event.payload["job_id"], id);
    assert_eq!(created_event.payload["schedule"], "*/5 * * * *");
    let cfg = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();
    let port = cron_runtime::cron_port(&handle, &cfg);
    let jobs = port.list().unwrap();
    assert_eq!(jobs.len(), 1);
    assert_eq!(jobs[0].id, id);
    assert!(port.delete(&id).unwrap());
    assert!(!port.delete(&id).unwrap());
    let events = handle.events().unwrap();
    assert!(
        events
            .iter()
            .any(|e| { e.kind == "cron_deleted" && e.payload["job_id"] == id })
    );
}

#[tokio::test]
async fn cron_tick_fires_prompt_turn_with_envelope_into_mock_model() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    unsafe { std::env::set_var("OMNICODE_SDK_CRON_KEY", "sk-cron") };
    let (url, requests) = serve(vec![text_step("cron handled")]);
    config(
        &home,
        &url,
        "[cron]\ntimezone = \"UTC\"\nno_jitter = true\n",
    );
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("cron fire").unwrap();
    let cfg: Config = omnicode_config::read_file(&home.join("config.toml"))
        .unwrap()
        .unwrap();

    let base = 1_767_268_800_000i64; // 2026-01-01T12:00:00Z
    let clock = Arc::new(omnicode_sdk::cron::ManualClock::new(base));
    let port = cron_runtime::cron_port_with_clock(&handle, &cfg, clock.clone());
    let tool = registry().resolve("CronCreate").unwrap().tool.clone();
    let ctx = ToolContext::new(&work).with_cron_port(port);
    let created = tool
        .execute(
            json!({
                "cron": "2026-01-01T12:05:00Z",
                "prompt": "check deploy",
                "recurring": false
            }),
            &ctx,
        )
        .await;
    assert!(!created.is_error, "{}", created.content);
    assert!(
        created
            .content
            .contains("nextFireAt: 2026-01-01T12:05:00+00:00"),
        "{}",
        created.content
    );
    assert!(created.content.contains("recurring: false"));
    let id = created
        .content
        .lines()
        .find_map(|l| l.strip_prefix("id: "))
        .unwrap()
        .to_string();

    clock.set(base + 300_000);
    let report = cron_runtime::tick_session_with_clock(&handle, &cfg, clock.clone()).unwrap();
    assert_eq!(report.fired.len(), 1);
    assert_eq!(report.fired[0].job_id, id);
    assert_eq!(report.fired[0].scheduled_instant, base + 300_000);
    let events = handle.events().unwrap();
    let injected = events
        .iter()
        .find(|e| e.kind == "prompt_submitted" && e.payload["source"] == "cron")
        .expect("cron prompt injected");
    assert_eq!(injected.payload["synthetic"], true);
    assert_eq!(injected.payload["job_id"], id);
    assert_eq!(injected.payload["session_id"], format!("cron-{id}"));
    assert_eq!(injected.payload["owner_session_id"], handle.id());
    assert_eq!(injected.payload["skip_memory"], true);
    assert_eq!(injected.payload["origin"]["kind"], "cron");
    assert_eq!(injected.payload["origin"]["jobId"], id);
    assert_eq!(injected.payload["coalesced_count"], 1);
    assert_eq!(injected.payload["stale"], false);
    let envelope = injected.payload["text"].as_str().unwrap();
    assert!(
        envelope.starts_with(&format!("<cron-fire jobId=\"{id}\"")),
        "{envelope}"
    );
    assert!(envelope.contains("<prompt>\ncheck deploy\n</prompt>"));
    let fired = events
        .iter()
        .find(|e| e.kind == "cron_fired")
        .expect("cron_fired event");
    assert_eq!(fired.payload["job_id"], id);
    assert_eq!(fired.payload["origin"]["jobId"], id);

    // The next model turn sees the injected envelope in its request history.
    let turn = handle.prompt("status?").unwrap();
    assert!(
        turn.events.iter().any(|e| e.kind == "assistant_message"),
        "{:?}",
        turn.events
    );
    let reqs = requests.lock().unwrap();
    assert_eq!(reqs.len(), 1);
    let body = serde_json::to_string(&reqs[0]).unwrap();
    assert!(body.contains("cron-fire"), "{body}");
    assert!(body.contains("check deploy"), "{body}");
    assert!(body.contains(&id), "{body}");
}
