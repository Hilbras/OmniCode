//! In-process MCP server helper: expose OmniCode tools over JSON-RPC without a
//! subprocess (like qwen's `createSdkMcpServer`).

use async_trait::async_trait;
use serde_json::{Value, json};

use crate::protocol::{McpError, PROTOCOL_VERSION};
use crate::transport::{InProcessHandler, InProcessTransport};

/// A tool registered on an in-process MCP server: name, description, schema, handler.
pub struct EmbeddedTool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
    pub handler: Box<dyn Fn(Value) -> std::result::Result<Value, String> + Send + Sync>,
}

/// An in-process MCP server that answers `initialize`, `tools/list`, `tools/call`, `ping`.
#[derive(Default)]
pub struct McpServerBuilder {
    tools: Vec<EmbeddedTool>,
}

impl McpServerBuilder {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tool(
        mut self,
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: Value,
        handler: impl Fn(Value) -> std::result::Result<Value, String> + Send + Sync + 'static,
    ) -> Self {
        self.tools.push(EmbeddedTool {
            name: name.into(),
            description: description.into(),
            input_schema,
            handler: Box::new(handler),
        });
        self
    }

    /// Build the transport for this server.
    pub fn into_transport(self) -> std::sync::Arc<InProcessTransport> {
        InProcessTransport::new(std::sync::Arc::new(self))
    }
}

#[async_trait]
impl InProcessHandler for McpServerBuilder {
    async fn request(&self, method: &str, params: Value) -> crate::Result<Value> {
        match method {
            "initialize" => Ok(json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "omnicode-in-process", "version": env!("CARGO_PKG_VERSION") }
            })),
            "notifications/initialized" => Ok(Value::Null),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({
                "tools": self.tools.iter().map(|t| json!({
                    "name": t.name,
                    "description": t.description,
                    "inputSchema": t.input_schema,
                })).collect::<Vec<_>>()
            })),
            "tools/call" => {
                let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(json!({}));
                let Some(tool) = self.tools.iter().find(|t| t.name == name) else {
                    return Err(McpError::Rpc {
                        code: -32602,
                        message: format!("unknown tool '{name}'"),
                    });
                };
                match (tool.handler)(args) {
                    Ok(value) => Ok(json!({
                        "content": [{ "type": "text", "text": value_text(&value) }],
                        "isError": false
                    })),
                    Err(e) => {
                        Ok(json!({ "content": [{ "type": "text", "text": e }], "isError": true }))
                    }
                }
            }
            other => Err(McpError::Rpc {
                code: -32601,
                message: format!("method not found: {other}"),
            }),
        }
    }
}

fn value_text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::McpClient;

    #[tokio::test]
    async fn in_process_server_lists_and_calls_tools() {
        let transport = McpServerBuilder::new()
            .tool(
                "add",
                "add two numbers",
                json!({"type": "object"}),
                |args| {
                    let a = args.get("a").and_then(|v| v.as_i64()).unwrap_or(0);
                    let b = args.get("b").and_then(|v| v.as_i64()).unwrap_or(0);
                    Ok(json!(format!("{}", a + b)))
                },
            )
            .tool("fail", "always fails", json!({"type": "object"}), |_| {
                Err("boom".into())
            })
            .into_transport();
        let mut client = McpClient::from_transport(transport, 5_000);
        client.initialize().await.unwrap();
        let tools = client.list_tools().await.unwrap();
        assert_eq!(tools.len(), 2);
        assert_eq!(tools[0].name, "add");
        let res = client
            .call_tool("add", json!({"a": 2, "b": 3}), None)
            .await
            .unwrap();
        assert!(!res.is_error);
        assert_eq!(res.text(), "5");
        let bad = client.call_tool("fail", json!({}), None).await.unwrap();
        assert!(bad.is_error);
        assert_eq!(bad.text(), "boom");
        let missing = client.call_tool("nope", json!({}), None).await;
        assert!(missing.is_err());
    }
}
