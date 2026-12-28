//! Wire contract: methods, capabilities, JSON-RPC envelopes for the SDK channel.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Protocol version of the SDK surface.
pub const SDK_PROTOCOL_VERSION: &str = "0.1.0";

/// Capabilities advertised by an OmniCode host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Capabilities {
    pub protocol_version: String,
    pub features: Vec<String>,
    pub sessions: bool,
    pub streaming: bool,
    pub approvals: bool,
    pub tools: bool,
    pub skills: bool,
    pub mcp: bool,
}

impl Default for Capabilities {
    fn default() -> Self {
        Self {
            protocol_version: SDK_PROTOCOL_VERSION.to_string(),
            features: vec![
                "sessions".into(),
                "events.cursor".into(),
                "approvals".into(),
                "tools".into(),
                "skills".into(),
                "mcp".into(),
            ],
            sessions: true,
            streaming: true,
            approvals: true,
            tools: true,
            skills: true,
            mcp: true,
        }
    }
}

/// Canonical RPC method names (string constants so TS/Python bindings can mirror).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Method {
    Capabilities,
    SessionCreate,
    SessionList,
    SessionGet,
    SessionRename,
    SessionFork,
    SessionExport,
    SessionImport,
    SessionUndo,
    SessionDelete,
    SessionEvent,
    EventsAfter,
    SessionSetModel,
    SessionSetPermission,
    SessionCompact,
    SessionPrompt,
    SessionSteer,
    SessionCancel,
    ApprovalRespond,
    ToolsList,
    SkillsList,
    SkillActivate,
}

impl Method {
    pub fn as_str(self) -> &'static str {
        match self {
            Method::Capabilities => "capabilities",
            Method::SessionCreate => "session.create",
            Method::SessionList => "session.list",
            Method::SessionGet => "session.get",
            Method::SessionRename => "session.rename",
            Method::SessionFork => "session.fork",
            Method::SessionExport => "session.export",
            Method::SessionImport => "session.import",
            Method::SessionUndo => "session.undo",
            Method::SessionDelete => "session.delete",
            Method::SessionEvent => "session.event",
            Method::EventsAfter => "events.after",
            Method::SessionSetModel => "session.set_model",
            Method::SessionSetPermission => "session.set_permission",
            Method::SessionCompact => "session.compact",
            Method::SessionPrompt => "session.prompt",
            Method::SessionSteer => "session.steer",
            Method::SessionCancel => "session.cancel",
            Method::ApprovalRespond => "approval.respond",
            Method::ToolsList => "tools.list",
            Method::SkillsList => "skills.list",
            Method::SkillActivate => "skill.activate",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        ALL.iter().find(|m| m.as_str() == s).copied()
    }
}

/// Every method in wire order.
pub const ALL: &[Method] = &[
    Method::Capabilities,
    Method::SessionCreate,
    Method::SessionList,
    Method::SessionGet,
    Method::SessionRename,
    Method::SessionFork,
    Method::SessionExport,
    Method::SessionImport,
    Method::SessionUndo,
    Method::SessionDelete,
    Method::SessionEvent,
    Method::EventsAfter,
    Method::SessionSetModel,
    Method::SessionSetPermission,
    Method::SessionCompact,
    Method::SessionPrompt,
    Method::SessionSteer,
    Method::SessionCancel,
    Method::ApprovalRespond,
    Method::ToolsList,
    Method::SkillsList,
    Method::SkillActivate,
];

/// A JSON-RPC request (id `None` = notification).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RpcRequest {
    pub jsonrpc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

impl RpcRequest {
    pub fn new(id: u64, method: impl Into<String>, params: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: Some(Value::from(id)),
            method: method.into(),
            params,
        }
    }
}

/// A JSON-RPC response.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RpcResponse {
    pub jsonrpc: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcErrorBody>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct RpcErrorBody {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl RpcResponse {
    pub fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: Some(id),
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Value, code: i64, message: impl Into<String>, data: Option<Value>) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: Some(id),
            result: None,
            error: Some(RpcErrorBody {
                code,
                message: message.into(),
                data,
            }),
        }
    }
}

/// JSON-RPC standard error codes used by the SDK.
pub mod codes {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
}
