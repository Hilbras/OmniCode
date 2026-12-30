//! MCP conformance fixtures (spec 0030c): config matrix, resources/prompts
//! result shapes, elicitation fail-closed admission and documented gaps.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use omnicode_mcp::McpClient;
use omnicode_mcp::config::{ServerConfig, parse_servers};
use omnicode_mcp::elicitation::ElicitationPolicy;
use omnicode_mcp::protocol::{JsonRpcMessage, McpError};
use serde_json::{Value, json};

const RESOURCES_LIST: &str = include_str!("fixtures/resources_list.json");
const RESOURCES_READ: &str = include_str!("fixtures/resources_read.json");
const PROMPTS_LIST: &str = include_str!("fixtures/prompts_list.json");
const PROMPTS_GET: &str = include_str!("fixtures/prompts_get.json");
const CONFIG_MATRIX: &str = include_str!("fixtures/config_matrix.json");

struct FixtureTransport {
    init_params: Mutex<Option<Value>>,
    responses: BTreeMap<String, Value>,
    notifications: Mutex<Vec<JsonRpcMessage>>,
}

impl FixtureTransport {
    fn new() -> Self {
        let mut responses = BTreeMap::new();
        responses.insert(
            "resources/list".into(),
            serde_json::from_str(RESOURCES_LIST).unwrap(),
        );
        responses.insert(
            "resources/read".into(),
            serde_json::from_str(RESOURCES_READ).unwrap(),
        );
        responses.insert(
            "prompts/list".into(),
            serde_json::from_str(PROMPTS_LIST).unwrap(),
        );
        responses.insert(
            "prompts/get".into(),
            serde_json::from_str(PROMPTS_GET).unwrap(),
        );
        responses.insert(
            "tools/list".into(),
            json!({"tools": [{"name": "echo", "description": "echo", "inputSchema": {"type": "object"}}]}),
        );
        Self {
            init_params: Mutex::new(None),
            responses,
            notifications: Mutex::new(Vec::new()),
        }
    }

    fn init_params(&self) -> Value {
        self.init_params
            .lock()
            .unwrap()
            .clone()
            .unwrap_or(Value::Null)
    }

    fn queue_notification(&self, message: JsonRpcMessage) {
        self.notifications.lock().unwrap().push(message);
    }
}

#[async_trait]
impl omnicode_mcp::Transport for FixtureTransport {
    async fn request(
        &self,
        method: &str,
        params: Value,
        _timeout_ms: u64,
    ) -> omnicode_mcp::Result<Value> {
        match method {
            "initialize" => {
                *self.init_params.lock().unwrap() = Some(params);
                Ok(json!({
                    "protocolVersion": "2025-06-18",
                    "capabilities": {"tools": {}, "resources": {}, "prompts": {}},
                    "serverInfo": {"name": "fixture", "version": "1.0"}
                }))
            }
            other => self
                .responses
                .get(other)
                .cloned()
                .ok_or_else(|| McpError::Rpc {
                    code: -32601,
                    message: format!("method not found: {other}"),
                }),
        }
    }

    async fn notify(&self, _method: &str, _params: Value) -> omnicode_mcp::Result<()> {
        Ok(())
    }

    async fn close(&self) -> omnicode_mcp::Result<()> {
        Ok(())
    }

    fn drain_notifications(&self) -> Vec<JsonRpcMessage> {
        std::mem::take(&mut *self.notifications.lock().unwrap())
    }
}

#[tokio::test]
async fn elicitation_is_advertised_only_when_enabled_and_allowlisted() {
    // Default (fail closed): initialize capabilities omit elicitation.
    let transport = Arc::new(FixtureTransport::new());
    let mut client = McpClient::from_transport(transport.clone(), 1_000).with_server_name("srv");
    client.initialize().await.unwrap();
    let params = transport.init_params();
    assert!(
        params["capabilities"].get("elicitation").is_none(),
        "{params}"
    );
    let err = client.admit_elicitation("Pick one").unwrap_err();
    assert!(err.contains("disabled"), "{err}");

    // Enabled but server not allowlisted: still not advertised.
    let transport = Arc::new(FixtureTransport::new());
    let mut client = McpClient::from_transport(transport.clone(), 1_000)
        .with_server_name("srv")
        .with_elicitation(ElicitationPolicy {
            enabled: true,
            allowed_servers: vec!["other".into()],
        });
    client.initialize().await.unwrap();
    assert!(
        transport.init_params()["capabilities"]
            .get("elicitation")
            .is_none()
    );
    assert!(client.admit_elicitation("Pick one").is_err());

    // Enabled + allowlisted: advertised and admitted; empty message refused.
    let transport = Arc::new(FixtureTransport::new());
    let mut client = McpClient::from_transport(transport.clone(), 1_000)
        .with_server_name("srv")
        .with_elicitation(ElicitationPolicy {
            enabled: true,
            allowed_servers: vec!["srv".into()],
        });
    transport.queue_notification(JsonRpcMessage {
        jsonrpc: "2.0".into(),
        id: Some(json!(99)),
        method: Some("elicitation/create".into()),
        params: Some(json!({"message": "Pick one"})),
        result: None,
        error: None,
    });
    client.initialize().await.unwrap();
    assert!(
        transport.init_params()["capabilities"]
            .get("elicitation")
            .is_some()
    );
    assert!(client.admit_elicitation("Pick one").is_ok());
    assert!(client.admit_elicitation("  ").is_err());
    // A queued server request never blocks client calls; it is drained.
    let tools = client.list_tools().await.unwrap();
    assert_eq!(tools.len(), 1);
    let queued = client.drain_notifications();
    assert_eq!(queued.len(), 1);
    assert_eq!(queued[0].method.as_deref(), Some("elicitation/create"));
}

#[tokio::test]
async fn resource_and_prompt_fixtures_decode_into_verified_shapes() {
    let transport = Arc::new(FixtureTransport::new());
    let mut client = McpClient::from_transport(transport, 1_000);
    client.initialize().await.unwrap();

    let resources = client.list_resources_typed().await.unwrap();
    assert_eq!(resources.resources.len(), 2);
    assert_eq!(resources.resources[0].uri, "file:///workspace/README.md");
    assert_eq!(resources.resources[0].name, "README");
    assert_eq!(
        resources.resources[0].mime_type.as_deref(),
        Some("text/markdown")
    );
    assert_eq!(resources.next_cursor.as_deref(), Some("page-2"));

    let read = client
        .read_resource_typed("file:///workspace/README.md")
        .await
        .unwrap();
    assert_eq!(read.contents.len(), 2);
    assert_eq!(read.contents[0].text.as_deref(), Some("# Demo\n"));
    assert_eq!(read.contents[1].blob.as_deref(), Some("iVBORw0KGgo="));

    let prompts = client.list_prompts_typed().await.unwrap();
    assert_eq!(prompts.prompts.len(), 1);
    assert_eq!(prompts.prompts[0].name, "review");
    assert_eq!(prompts.prompts[0].arguments[0].name, "target");
    assert!(prompts.prompts[0].arguments[0].required);
    assert!(!prompts.prompts[0].arguments[1].required);

    let prompt = client
        .get_prompt_typed("review", json!({"target": "src/lib.rs"}))
        .await
        .unwrap();
    assert_eq!(prompt.description.as_deref(), Some("Review a diff"));
    assert_eq!(prompt.messages.len(), 1);
    assert_eq!(prompt.messages[0].role, "user");
    assert_eq!(prompt.messages[0].content["text"], "Review src/lib.rs");

    // Malformed result shape is a typed protocol error.
    let transport = Arc::new(FixtureTransport::new());
    let mut malformed = McpClient::from_transport(transport, 1_000);
    malformed.initialize().await.unwrap();
    let bad = McpClient::from_transport(
        Arc::new(FixtureTransport {
            init_params: Mutex::new(None),
            responses: BTreeMap::from([(
                "resources/list".to_string(),
                json!({"resources": "nope"}),
            )]),
            notifications: Mutex::new(Vec::new()),
        }),
        1_000,
    );
    let mut bad = bad;
    bad.initialize().await.unwrap();
    let err = bad.list_resources_typed().await.unwrap_err();
    assert!(matches!(err, McpError::Protocol(_)), "{err}");
    assert!(err.to_string().contains("resources/list"), "{err}");
}

#[test]
fn config_matrix_fixture_and_known_gaps() {
    let document: Value = serde_json::from_str(CONFIG_MATRIX).unwrap();
    let servers = parse_servers(&document).unwrap();
    assert_eq!(servers.len(), 3);
    match &servers["local"] {
        ServerConfig::Stdio(stdio) => {
            assert_eq!(stdio.command, "npx");
            assert_eq!(stdio.args, vec!["-y", "server"]);
            assert_eq!(stdio.env["NODE_ENV"], "production");
            assert_eq!(stdio.common.elicitation, Some(true));
            assert_eq!(
                stdio.common.elicitation_allowlist.as_deref(),
                Some(&["local".to_string()][..])
            );
        }
        other => panic!("local should be stdio, got {:?}", other),
    }
    match &servers["remote-http"] {
        ServerConfig::Http(remote) => {
            assert_eq!(remote.url, "https://mcp.example.com/mcp");
            assert_eq!(remote.headers["X-Tenant"], "acme");
            assert_eq!(remote.bearer_token_env_var.as_deref(), Some("MCP_TOKEN"));
        }
        other => panic!("remote-http should be http, got {:?}", other),
    }
    match &servers["remote-sse"] {
        ServerConfig::Sse(remote) => {
            assert_eq!(remote.auth.as_deref(), Some("oauth"));
            assert_eq!(remote.common.deferred, Some(true));
            assert_eq!(
                remote.common.enabled_tools.as_deref(),
                Some(&["echo".to_string()][..])
            );
        }
        other => panic!("remote-sse should be sse, got {:?}", other),
    }
    let spec = include_str!("../../../specs/0030-mcp-remote.md");
    for gap in [
        "Known gaps",
        "GET SSE listener",
        "server-initiated requests",
        "sampling",
    ] {
        assert!(spec.contains(gap), "spec missing known gap marker: {gap}");
    }
}
