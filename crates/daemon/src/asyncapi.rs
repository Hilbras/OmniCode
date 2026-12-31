//! AsyncAPI document for the `/ws` frame protocol, rendered from the typed
//! frame structs in `contract.rs` (the same types the handlers serialize and
//! parse). Never hand-edited; `omnicode daemon schema` regenerates it.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde_json::{Map, Value, json};

use crate::contract::{
    ApprovalDecisionFrame, ApprovalRequestFrame, ApprovalResolvedFrame, ErrorFrame, EventFrame,
    PingFrame, PongFrame, QuestionAnswerFrame, QuestionRequestFrame, QuestionResolvedFrame,
    SubscribeFrame, SubscribedFrame, TerminalAttachFrame, TerminalAttachedFrame,
    TerminalDetachFrame, TerminalDetachedFrame, UnsubscribeFrame, UnsubscribedFrame,
};

/// Which side sends a frame type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    ClientToServer,
    ServerToClient,
}

pub struct FrameSpec {
    /// Rust/TypeScript type name.
    pub name: &'static str,
    /// Wire discriminator (`"type"` value).
    pub wire: &'static str,
    pub direction: Direction,
    pub schema: fn() -> Value,
}

fn build<T: JsonSchema>() -> Value {
    serde_json::to_value(schemars::schema_for!(T)).unwrap_or(Value::Null)
}

const fn frame<T: JsonSchema>(
    name: &'static str,
    wire: &'static str,
    direction: Direction,
) -> FrameSpec {
    FrameSpec {
        name,
        wire,
        direction,
        schema: build::<T>,
    }
}

/// Every frame type, by direction.
pub static FRAMES: &[FrameSpec] = &[
    frame::<PingFrame>("PingFrame", "ping", Direction::ClientToServer),
    frame::<SubscribeFrame>("SubscribeFrame", "subscribe", Direction::ClientToServer),
    frame::<UnsubscribeFrame>("UnsubscribeFrame", "unsubscribe", Direction::ClientToServer),
    frame::<ApprovalDecisionFrame>(
        "ApprovalDecisionFrame",
        "approval_decision",
        Direction::ClientToServer,
    ),
    frame::<QuestionAnswerFrame>(
        "QuestionAnswerFrame",
        "question_answer",
        Direction::ClientToServer,
    ),
    frame::<TerminalAttachFrame>(
        "TerminalAttachFrame",
        "terminal_attach",
        Direction::ClientToServer,
    ),
    frame::<TerminalDetachFrame>(
        "TerminalDetachFrame",
        "terminal_detach",
        Direction::ClientToServer,
    ),
    frame::<PongFrame>("PongFrame", "pong", Direction::ServerToClient),
    frame::<SubscribedFrame>("SubscribedFrame", "subscribed", Direction::ServerToClient),
    frame::<UnsubscribedFrame>(
        "UnsubscribedFrame",
        "unsubscribed",
        Direction::ServerToClient,
    ),
    frame::<EventFrame>("EventFrame", "event", Direction::ServerToClient),
    frame::<ErrorFrame>("ErrorFrame", "error", Direction::ServerToClient),
    frame::<ApprovalRequestFrame>(
        "ApprovalRequestFrame",
        "approval_request",
        Direction::ServerToClient,
    ),
    frame::<ApprovalResolvedFrame>(
        "ApprovalResolvedFrame",
        "approval_resolved",
        Direction::ServerToClient,
    ),
    frame::<QuestionRequestFrame>(
        "QuestionRequestFrame",
        "question_request",
        Direction::ServerToClient,
    ),
    frame::<QuestionResolvedFrame>(
        "QuestionResolvedFrame",
        "question_resolved",
        Direction::ServerToClient,
    ),
    frame::<TerminalAttachedFrame>(
        "TerminalAttachedFrame",
        "terminal_attached",
        Direction::ServerToClient,
    ),
    frame::<TerminalDetachedFrame>(
        "TerminalDetachedFrame",
        "terminal_detached",
        Direction::ServerToClient,
    ),
];

/// Frame names per direction, in table order.
pub fn names(direction: Direction) -> Vec<&'static str> {
    FRAMES
        .iter()
        .filter(|frame| frame.direction == direction)
        .map(|frame| frame.name)
        .collect()
}

/// Root schema of one frame with its `type` discriminator injected.
pub fn frame_schema(spec: &FrameSpec) -> Value {
    let mut schema = (spec.schema)();
    let Some(object) = schema.as_object_mut() else {
        return schema;
    };
    let mut required: Vec<Value> = object
        .get("required")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if !required.iter().any(|value| value == "type") {
        required.push(json!("type"));
    }
    object.insert("required".into(), Value::Array(required));
    let mut properties = object
        .get("properties")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    properties.insert(
        "type".into(),
        json!({ "type": "string", "const": spec.wire }),
    );
    object.insert("properties".into(), Value::Object(properties));
    schema
}

/// Split frame schemas from the shared definitions they reference.
pub fn components() -> (BTreeMap<String, Value>, BTreeMap<String, Value>) {
    let mut frames = BTreeMap::new();
    let mut defs = BTreeMap::new();
    for spec in FRAMES {
        let mut schema = frame_schema(spec);
        if let Some(object) = schema.as_object_mut()
            && let Some(nested) = object.remove("$defs")
            && let Some(nested) = nested.as_object()
        {
            for (name, definition) in nested {
                defs.insert(name.clone(), definition.clone());
            }
        }
        frames.insert(spec.name.to_string(), schema);
    }
    (frames, defs)
}

/// Frame-level error codes carried by `error` frames.
const FRAME_ERRORS: &[(&str, &str)] = &[
    ("invalid_json", "Text frame is not valid JSON"),
    (
        "invalid_request",
        "Unknown frame type, unknown key (path points at it) or malformed frame",
    ),
    ("forbidden_grant", "Frame needs the `interactive` grant"),
    ("not_found", "Unknown session id or pending request id"),
    ("conflict", "Request already resolved by another client"),
    (
        "subscriber_overflow",
        "This connection's event queue overflowed; it is closed after draining accepted frames",
    ),
    ("internal", "Unexpected server failure"),
];

/// Grant capabilities on the socket.
const GRANTS: &[(&str, &str)] = &[
    ("read", "Subscribe, replay and live events"),
    (
        "interactive",
        "Everything above plus approval/question requests and decisions",
    ),
    ("admin", "Everything above (the per-start token)"),
];

fn table(rows: &[(&str, &str)]) -> Value {
    let mut out = Map::new();
    for (key, text) in rows {
        out.insert((*key).to_string(), json!(text));
    }
    Value::Object(out)
}

/// The AsyncAPI 2.6 document for `/ws`.
pub fn document() -> Value {
    let (frames, defs) = components();
    let mut schemas = defs;
    schemas.extend(frames);
    let references = |direction: Direction| -> Vec<Value> {
        names(direction)
            .iter()
            .map(|name| json!({ "$ref": format!("#/components/schemas/{name}") }))
            .collect()
    };
    json!({
        "asyncapi": "2.6.0",
        "id": "urn:omnicode:daemon:ws",
        "info": {
            "title": "OmniCode daemon WebSocket protocol",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "JSON text frames exchanged on `/ws`. Client frames reject unknown keys with the JSON-pointer path of the offender. Reconnect with `subscribe` and `after` = last processed `seq`; replay, one `log_sync` marker and live delivery are gap-free.",
        },
        "servers": {
            "local": {
                "url": "ws://127.0.0.1:{port}/ws",
                "protocol": "ws",
                "description": "Loopback listener. Authenticate with a single-use ticket from `POST /api/v1/ws/ticket`, a bearer token or the `omnicode_session` cookie.",
                "variables": {
                    "port": { "default": "0", "description": "Ephemeral unless `[daemon].port` is set" },
                },
                "security": [{ "ticket": [] }, { "bearerAuth": [] }],
            },
        },
        "channels": {
            "/ws": {
                "description": "Session event stream, approvals and questions.",
                "publish": {
                    "operationId": "sendClientFrame",
                    "summary": "Client → server frames",
                    "message": { "oneOf": references(Direction::ClientToServer) },
                },
                "subscribe": {
                    "operationId": "receiveServerFrame",
                    "summary": "Server → client frames",
                    "message": { "oneOf": references(Direction::ServerToClient) },
                },
            },
        },
        "components": {
            "schemas": schemas,
            "securitySchemes": {
                "ticket": {
                    "type": "httpApiKey",
                    "in": "query",
                    "name": "ticket",
                    "description": "Single-use, 30 s ticket from `POST /api/v1/ws/ticket`.",
                },
                "bearerAuth": {
                    "type": "http",
                    "scheme": "bearer",
                    "description": "Per-start token (admin) or an exchanged session id; the `omnicode_session` cookie is accepted on the upgrade handshake too.",
                },
            },
        },
        "x-grants": table(GRANTS),
        "x-frame-error-codes": table(FRAME_ERRORS),
    })
}
