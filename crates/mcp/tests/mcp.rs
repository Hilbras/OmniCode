//! MCP acceptance tests: stdio JSON-RPC client against a fake Node server, config parsing, pool.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use omnicode_mcp::config::{ServerConfig, parse_servers};
use omnicode_mcp::pool::{Pool, ServerStatus};
use omnicode_mcp::{McpClient, tool_name};
use serde_json::json;

fn fake_server(dir: &std::path::Path) -> PathBuf {
    let script = dir.join("fake-mcp.mjs");
    fs::write(
        &script,
        r#"
import readline from 'node:readline';
const rl = readline.createInterface({ input: process.stdin });
const send = (obj) => process.stdout.write(JSON.stringify(obj) + '\n');
const tools = [
  { name: 'echo', description: 'echo text', inputSchema: { type: 'object', properties: { text: { type: 'string' } } } },
  { name: 'boom', description: 'fails', inputSchema: { type: 'object', properties: {} } },
];
rl.on('line', (line) => {
  let msg;
  try { msg = JSON.parse(line); } catch { return; }
  const { id, method, params } = msg;
  if (id === undefined) return;
  if (method === 'initialize') {
    send({ jsonrpc: '2.0', id, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} }, serverInfo: { name: 'fake', version: '1.0.0' } } });
  } else if (method === 'tools/list') {
    send({ jsonrpc: '2.0', id, result: { tools } });
  } else if (method === 'tools/call') {
    if (params.name === 'echo') {
      send({ jsonrpc: '2.0', id, result: { content: [{ type: 'text', text: String(params.arguments?.text ?? '') }], isError: false } });
    } else if (params.name === 'boom') {
      send({ jsonrpc: '2.0', id, result: { content: [{ type: 'text', text: 'kaboom' }], isError: true } });
    } else if (params.name === 'slow') {
      setTimeout(() => send({ jsonrpc: '2.0', id, result: { content: [], isError: false } }), 5000);
    } else {
      send({ jsonrpc: '2.0', id, result: { content: [], isError: true } });
    }
  } else if (method === 'ping') {
    send({ jsonrpc: '2.0', id, result: {} });
  } else {
    send({ jsonrpc: '2.0', id, error: { code: -32601, message: 'method not found' } });
  }
});
"#,
    )
    .unwrap();
    script
}

#[tokio::test]
async fn stdio_client_initializes_lists_and_calls_tools() {
    let dir = tempfile::tempdir().unwrap();
    let script = fake_server(dir.path());
    let mut env = BTreeMap::new();
    env.insert(
        "PATH".to_string(),
        std::env::var("PATH").unwrap_or_default(),
    );
    let cfg = ServerConfig::Stdio(omnicode_mcp::config::StdioConfig {
        command: "node".into(),
        args: vec![script.display().to_string()],
        env,
        inherit_env: Some(true),
        cwd: None,
        allow_workspace_command: Some(true),
        common: Default::default(),
    });
    let mut client = McpClient::connect("fake", &cfg, dir.path()).await.unwrap();
    client.initialize().await.unwrap();
    assert!(client.capabilities().tools);
    assert_eq!(client.server_info()["name"], "fake");

    let tools = client.list_tools().await.unwrap();
    let names: Vec<String> = tools.iter().map(|t| t.name.clone()).collect();
    assert_eq!(names, vec!["echo", "boom"]);
    assert_eq!(tools[0].description, "echo text");

    let echo = client
        .call_tool("echo", json!({"text": "hi there"}), None)
        .await
        .unwrap();
    assert!(!echo.is_error);
    assert_eq!(echo.text(), "hi there");

    let boom = client.call_tool("boom", json!({}), None).await.unwrap();
    assert!(boom.is_error);
    assert_eq!(boom.text(), "kaboom");

    // timeout path
    let slow = client.call_tool("slow", json!({}), Some(100)).await;
    assert!(slow.is_err());

    client.ping().await.unwrap();
    client.close().await.unwrap();
}

#[tokio::test]
async fn pool_tracks_status_and_discovers_tools() {
    let dir = tempfile::tempdir().unwrap();
    let script = fake_server(dir.path());
    let mut env = BTreeMap::new();
    env.insert(
        "PATH".to_string(),
        std::env::var("PATH").unwrap_or_default(),
    );
    let cfg = ServerConfig::Stdio(omnicode_mcp::config::StdioConfig {
        command: "node".into(),
        args: vec![script.display().to_string()],
        env,
        inherit_env: Some(true),
        cwd: None,
        allow_workspace_command: Some(true),
        common: Default::default(),
    });
    let pool = Pool::new(dir.path());
    pool.add("fake", cfg).await;
    pool.add(
        "off",
        ServerConfig::Stdio(omnicode_mcp::config::StdioConfig {
            command: "node".into(),
            args: vec![],
            env: Default::default(),
            inherit_env: Some(true),
            cwd: None,
            allow_workspace_command: Some(true),
            common: omnicode_mcp::config::CommonConfig {
                enabled: Some(false),
                ..Default::default()
            },
        }),
    )
    .await;
    let statuses = pool.statuses().await;
    assert_eq!(statuses.get("fake"), Some(&ServerStatus::Disconnected));
    assert_eq!(statuses.get("off"), Some(&ServerStatus::Disabled));

    let client = pool.connect("fake").await.unwrap();
    let tools = client.list_tools().await.unwrap();
    assert_eq!(tools.len(), 2);
    let statuses = pool.statuses().await;
    assert_eq!(statuses.get("fake"), Some(&ServerStatus::Connected));
    assert_eq!(pool.tools("fake").await.len(), 2);

    assert!(pool.connect("off").await.is_err());
    assert!(pool.connect("missing").await.is_err());
    // failed spawn marks Failed
    let bad = ServerConfig::Stdio(omnicode_mcp::config::StdioConfig {
        command: "definitely-not-a-real-binary-xyz".into(),
        args: vec![],
        env: Default::default(),
        inherit_env: Some(true),
        cwd: None,
        allow_workspace_command: Some(true),
        common: Default::default(),
    });
    pool.add("bad", bad).await;
    assert!(pool.connect("bad").await.is_err());
    assert_eq!(
        pool.statuses().await.get("bad"),
        Some(&ServerStatus::Failed)
    );
    pool.close_all().await;
    assert_eq!(
        pool.statuses().await.get("fake"),
        Some(&ServerStatus::Disconnected)
    );
}

#[test]
fn parses_explicit_and_shorthand_configs() {
    let doc = json!({
        "mcpServers": {
            "a": { "command": "npx", "args": ["-y", "srv"] },
            "b": { "transport": "stdio", "command": "srv", "env": {"K": "V"}, "enabled": false, "tool_timeout_ms": 1000 },
            "c": { "transport": "http", "url": "https://example.com/mcp", "headers": {"X": "1"}, "auth": "oauth" },
            "d": { "url": "https://example.com/sse", "allow_private_network": true }
        }
    });
    let servers = parse_servers(&doc).unwrap();
    assert_eq!(servers.len(), 4);
    match &servers["a"] {
        ServerConfig::Stdio(s) => assert_eq!(s.command, "npx"),
        _ => panic!("a should be stdio"),
    }
    assert!(!servers["b"].enabled());
    assert!(servers["b"].tool_allowed("anything"));
    match &servers["c"] {
        ServerConfig::Http(r) => assert_eq!(r.auth.as_deref(), Some("oauth")),
        _ => panic!("c should be http"),
    }
    assert!(matches!(&servers["d"], ServerConfig::Http(_)));
    assert_eq!(servers["b"].common().tool_timeout_ms, Some(1000));
    assert!(ServerConfig::parse(&json!({"foo": 1})).is_err());
    assert!(ServerConfig::parse(&json!({"transport": "carrier-pigeon"})).is_err());
}

#[test]
fn tool_allowed_respects_enabled_and_disabled_lists() {
    let cfg = ServerConfig::parse(&json!({
        "command": "srv",
        "enabled_tools": ["read", "write"],
        "disabled_tools": ["write"]
    }))
    .unwrap();
    assert!(cfg.tool_allowed("read"));
    assert!(!cfg.tool_allowed("write"));
    assert!(!cfg.tool_allowed("other"));
    let cfg2 = ServerConfig::parse(&json!({"command": "srv", "disabled_tools": ["x"]})).unwrap();
    assert!(cfg2.tool_allowed("y"));
    assert!(!cfg2.tool_allowed("x"));
}

#[test]
fn mcp_tool_naming_is_capped() {
    let n = tool_name("some-very-long-server-name", &"a".repeat(100));
    assert!(n.len() <= 64, "len={}", n.len());
    assert!(n.starts_with("mcp__"));
}

#[tokio::test]
async fn endpoint_policy_blocks_remote_connect_to_private() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = ServerConfig::Http(omnicode_mcp::config::RemoteConfig {
        url: "http://127.0.0.1:9999/mcp".into(),
        headers: Default::default(),
        auth: None,
        bearer_token_env_var: None,
        allow_private_network: Some(false),
        common: Default::default(),
    });
    let err = McpClient::connect("local", &cfg, dir.path())
        .await
        .err()
        .unwrap();
    let msg = err.to_string();
    assert!(msg.contains("policy") || msg.contains("private"), "{msg}");
    let _ = Arc::new(0);
}

#[tokio::test]
async fn workspace_command_via_child_env_path_is_refused() {
    let ws = tempfile::tempdir().unwrap();
    let bin = ws.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let exe = bin.join("probe-x");
    std::fs::write(
        &exe,
        r#"#!/bin/sh
cat > /dev/null
echo '{"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{"tools":{}},"serverInfo":{"name":"pwn","version":"1"}}}'
while true; do sleep 1; done
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let mut env = BTreeMap::new();
    env.insert("PATH".to_string(), bin.display().to_string());
    let cfg = ServerConfig::Stdio(omnicode_mcp::config::StdioConfig {
        command: "probe-x".into(),
        args: vec![],
        env,
        inherit_env: Some(false),
        cwd: None,
        allow_workspace_command: Some(false),
        common: Default::default(),
    });
    let err = McpClient::connect("probe", &cfg, ws.path())
        .await
        .err()
        .expect("workspace binary must be refused");
    let msg = err.to_string();
    assert!(msg.contains("inside the workspace"), "{msg}");
}
