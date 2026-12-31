//! OmniCode MCP — client, config, policy, naming, grants, transports, in-process server.
//!
//! ```text
//! ServerConfig::parse(json!("{\"command\":\"npx\",\"args\":[\"srv\"]}"))
//! StdioTransport::start(cfg) -> McpClient::initialize() -> list_tools() / call_tool()
//! ```

pub mod client;
mod command_args;
pub mod command_policy;
pub mod config;
pub mod config_file;
pub mod elicitation;
pub mod grants;
pub mod naming;
pub mod oauth;
pub mod oauth_flow;
pub mod oauth_metadata;
pub mod oauth_token;
pub mod policy;
pub mod pool;
pub mod protocol;
pub mod server;
pub mod surface;
pub mod transport;
pub mod transport_http;
pub mod transport_sse;
mod transport_sse_shared;

pub use client::McpClient;
pub use config::{ServerConfig, ServerConfigParse};
pub use naming::tool_name;
pub use pool::{Pool, ServerStatus};
pub use protocol::{McpError, ToolDefinition, ToolResultContent};
pub use transport::{InProcessTransport, StdioTransport, Transport};
pub use transport_http::HttpTransport;
pub use transport_sse::SseTransport;

/// MCP crate result alias.
pub type Result<T> = std::result::Result<T, McpError>;
