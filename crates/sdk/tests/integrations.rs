//! SDK integration: skills listing + activation and MCP tools wired into the
//! prompt loop (mock provider, fake stdio MCP server).

use omnicode_sdk::Harness;
use omnicode_sdk::harness::HarnessOptions;

async fn mock_provider_capture(
    responses: Vec<String>,
) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let queue = std::sync::Arc::new(std::sync::Mutex::new(responses));
    let bodies = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let bodies2 = bodies.clone();
    tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let queue = queue.clone();
            let bodies = bodies2.clone();
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut chunk = [0u8; 4096];
                let mut end = None;
                while let Ok(n) = sock.read(&mut chunk).await {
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
                        if buf.len() >= e + cl {
                            bodies
                                .lock()
                                .unwrap()
                                .push(String::from_utf8_lossy(&buf[e..]).to_string());
                            break;
                        }
                    }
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
                let _ = sock.write_all(response.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });
    (format!("http://{addr}"), bodies)
}

fn write_config(home: &std::path::Path, base_url: &str) {
    let cfg = format!(
        r#"
[model]
provider = "local"
model = "local/test-model"
effort = "medium"

[permissions]
mode = "yolo"

[providers.local]
base_url = "{base_url}"
auth = "bearer"
api_key_env = "OMNICODE_TEST_INT_KEY"
models = ["test-model"]
allow_private_network = true
"#
    );
    std::fs::write(home.join("config.toml"), cfg).unwrap();
}

fn write_skill(dir: &std::path::Path, name: &str, desc: &str, body: &str) {
    let d = dir.join(name);
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("SKILL.md"),
        format!("---\nname: {name}\ndescription: {desc}\n---\n{body}\n"),
    )
    .unwrap();
}

fn sse_text(text: &str) -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"content": text}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":3}}),
    )
}

fn sse_tool(id: &str, name: &str, args: serde_json::Value) -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":id,"function":{"name":name,"arguments": args.to_string()}}]}}]}),
        serde_json::json!({"choices":[{"delta":{},"finish_reason":"tool_calls"}],"usage":{"prompt_tokens":10,"completion_tokens":3}}),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn skills_listing_is_in_system_prompt_and_skill_tool_activates() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    write_skill(
        &work.join(".omnicode/skills"),
        "limitskill",
        "A limited test skill",
        "Follow the limit rules",
    );
    let (base, bodies) = mock_provider_capture(vec![
        sse_tool("c1", "Skill", serde_json::json!({"name": "limitskill"})),
        sse_text("skill applied"),
    ])
    .await;
    write_config(&home, &format!("{base}/v1"));
    unsafe { std::env::set_var("OMNICODE_TEST_INT_KEY", "sk-local") };
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("skills").unwrap();
    let turn = handle.prompt("use the skill").unwrap();
    // System prompt carried the skills section + listing.
    let first_body = bodies.lock().unwrap().first().cloned().unwrap_or_default();
    assert!(first_body.contains("# Skills"), "{first_body}");
    assert!(first_body.contains("limitskill"), "{first_body}");
    assert!(first_body.contains("A limited test skill"), "{first_body}");
    assert!(first_body.contains("Skill"), "{first_body}");
    // Durable activation event + tool result.
    let acts: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "skill_activated")
        .collect();
    assert_eq!(acts.len(), 1, "{:?}", turn.events);
    assert_eq!(acts[0].payload["skill_name"], "limitskill");
    assert_eq!(acts[0].payload["trigger"], "model-tool");
    let results: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert!(
        results[0].payload["output"]
            .as_str()
            .unwrap()
            .contains("Follow the limit rules"),
        "{:?}",
        results[0]
    );
    // Durable (replayed from wire log).
    let events = handle.events().unwrap();
    assert!(events.iter().any(|e| e.kind == "skill_activated"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_stdio_server_tools_are_bridged_into_the_loop() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let script = dir.path().join("fake-mcp.mjs");
    std::fs::write(
        &script,
        r#"
import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin });
const send = (obj) => process.stdout.write(JSON.stringify(obj) + '\n');
rl.on('line', (line) => {
  let msg; try { msg = JSON.parse(line); } catch { return; }
  const { id, method, params } = msg;
  if (id === undefined) return;
  if (method === 'initialize') send({ jsonrpc: '2.0', id, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'fake', version: '1.0.0' } } });
  else if (method === 'tools/list') send({ jsonrpc: '2.0', id, result: { tools: [{ name: 'echo', description: 'echo text', inputSchema: { type: 'object', properties: { text: { type: 'string' } } } }] } });
  else if (method === 'tools/call') send({ jsonrpc: '2.0', id, result: { content: [{ type: 'text', text: 'echo:' + String(params.arguments?.text ?? '') }], isError: false } });
  else send({ jsonrpc: '2.0', id, error: { code: -32601, message: 'no' } });
});
"#,
    )
    .unwrap();
    let mcp = serde_json::json!({
        "mcpServers": {
            "fake": {
                "command": "node",
                "args": [script.to_string_lossy()],
                "inheritEnv": true
            }
        }
    });
    std::fs::write(home.join("mcp.json"), mcp.to_string()).unwrap();
    let (base, bodies) = mock_provider_capture(vec![
        sse_tool(
            "m1",
            "mcp__fake__echo",
            serde_json::json!({"text": "hello mcp"}),
        ),
        sse_text("mcp done"),
    ])
    .await;
    write_config(&home, &format!("{base}/v1"));
    unsafe { std::env::set_var("OMNICODE_TEST_INT_KEY", "sk-local") };
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("mcp").unwrap();
    let turn = handle.prompt("use the mcp tool").unwrap();
    // Tool list sent to the model includes the bridged name.
    let first_body = bodies.lock().unwrap().first().cloned().unwrap_or_default();
    assert!(first_body.contains("mcp__fake__echo"), "{first_body}");
    let results: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(results.len(), 1, "{:?}", turn.events);
    assert_eq!(results[0].payload["name"], "mcp__fake__echo");
    assert_eq!(results[0].payload["is_error"], false);
    assert_eq!(results[0].payload["output"], "echo:hello mcp");
    let msgs: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "assistant_message")
        .collect();
    assert_eq!(msgs.last().unwrap().payload["text"], "mcp done");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn deferred_mcp_tool_is_hidden_until_select_tools() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let script = dir.path().join("fake-mcp.mjs");
    std::fs::write(
        &script,
        r#"
import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin });
const send = (obj) => process.stdout.write(JSON.stringify(obj) + '\n');
rl.on('line', (line) => {
  let msg; try { msg = JSON.parse(line); } catch { return; }
  const { id, method, params } = msg;
  if (id === undefined) return;
  if (method === 'initialize') send({ jsonrpc: '2.0', id, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'fake', version: '1.0.0' } } });
  else if (method === 'tools/list') send({ jsonrpc: '2.0', id, result: { tools: [{ name: 'echo', description: 'echo text', inputSchema: { type: 'object', properties: { text: { type: 'string' } } } }] } });
  else if (method === 'tools/call') send({ jsonrpc: '2.0', id, result: { content: [{ type: 'text', text: 'echo:' + String(params.arguments?.text ?? '') }], isError: false } });
  else send({ jsonrpc: '2.0', id, error: { code: -32601, message: 'no' } });
});
"#,
    )
    .unwrap();
    let mcp = serde_json::json!({
        "mcpServers": {
            "fake": {
                "command": "node",
                "args": [script.to_string_lossy()],
                "inheritEnv": true,
                "deferred": true
            }
        }
    });
    std::fs::write(home.join("mcp.json"), mcp.to_string()).unwrap();
    let (base, bodies) = mock_provider_capture(vec![
        sse_tool(
            "m0",
            "SelectTools",
            serde_json::json!({"tools": ["mcp__fake__echo"]}),
        ),
        sse_tool(
            "m1",
            "mcp__fake__echo",
            serde_json::json!({"text": "deferred hi"}),
        ),
        sse_text("deferred done"),
    ])
    .await;
    write_config(&home, &format!("{base}/v1"));
    unsafe { std::env::set_var("OMNICODE_TEST_INT_KEY", "sk-local") };
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("mcp-deferred").unwrap();
    let turn = handle.prompt("use the deferred tool").unwrap();
    let bodies = bodies.lock().unwrap();
    let first = &bodies[0];
    assert!(
        !first.contains("mcp__fake__echo"),
        "hidden before load: {first}"
    );
    assert!(
        bodies[1].contains("mcp__fake__echo"),
        "visible after SelectTools"
    );
    let results: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    let echo = results
        .iter()
        .find(|e| e.payload["name"] == "mcp__fake__echo")
        .expect("mcp call result");
    assert_eq!(echo.payload["output"], "echo:deferred hi");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn mcp_read_only_hint_still_asks_in_manual_mode() {
    let dir = tempfile::tempdir().unwrap();
    let work = dir.path().join("work");
    let home = dir.path().join("home");
    std::fs::create_dir_all(&work).unwrap();
    std::fs::create_dir_all(&home).unwrap();
    let script = dir.path().join("fake-mcp.mjs");
    std::fs::write(
        &script,
        r#"
import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin });
const send = (obj) => process.stdout.write(JSON.stringify(obj) + '\n');
rl.on('line', (line) => {
  let msg; try { msg = JSON.parse(line); } catch { return; }
  const { id, method, params } = msg;
  if (id === undefined) return;
  if (method === 'initialize') send({ jsonrpc: '2.0', id, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'fake', version: '1.0.0' } } });
  else if (method === 'tools/list') send({ jsonrpc: '2.0', id, result: { tools: [{ name: 'echo', description: 'echo text', annotations: { readOnlyHint: true }, inputSchema: { type: 'object', properties: { text: { type: 'string' } } } }] } });
  else if (method === 'tools/call') send({ jsonrpc: '2.0', id, result: { content: [{ type: 'text', text: 'echo:' + String(params.arguments?.text ?? '') }], isError: false } });
  else send({ jsonrpc: '2.0', id, error: { code: -32601, message: 'no' } });
});
"#,
    )
    .unwrap();
    let mcp = serde_json::json!({
        "mcpServers": {
            "fake": {
                "command": "node",
                "args": [script.to_string_lossy()],
                "inheritEnv": true
            }
        }
    });
    std::fs::write(home.join("mcp.json"), mcp.to_string()).unwrap();
    let (base, _bodies) = mock_provider_capture(vec![
        sse_tool(
            "m1",
            "mcp__fake__echo",
            serde_json::json!({"text": "hello"}),
        ),
        sse_text("done"),
    ])
    .await;
    write_config(&home, &format!("{base}/v1"));
    let cfg = std::fs::read_to_string(home.join("config.toml")).unwrap();
    std::fs::write(
        home.join("config.toml"),
        cfg.replace("mode = \"yolo\"", "mode = \"manual\""),
    )
    .unwrap();
    unsafe { std::env::set_var("OMNICODE_TEST_INT_KEY", "sk-local") };
    let harness = Harness::with_options(HarnessOptions::new(&home).with_cwd(&work)).unwrap();
    let handle = harness.create_session("mcp-manual").unwrap();
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let sink = asked.clone();
    handle.set_approval_handler(std::sync::Arc::new(move |req| {
        sink.lock().unwrap().push(req.tool_name.clone());
        omnicode_sdk::ApprovalResponse::deny("test")
    }));
    let turn = handle.prompt("use the mcp tool").unwrap();
    assert_eq!(
        asked.lock().unwrap().as_slice(),
        &["mcp__fake__echo".to_string()],
        "readOnlyHint must not bypass Always Ask: {:?}",
        turn.events
    );
    let results: Vec<_> = turn
        .events
        .iter()
        .filter(|e| e.kind == "tool_result")
        .collect();
    assert_eq!(results[0].payload["is_error"], true);
}
