//! Typed daemon wire contract: WebSocket frames in both directions plus the
//! HTTP envelope. Server frames serialize from these types (`server.rs`) and
//! client frames parse into them (`client.rs`); every unknown or mistyped key
//! is rejected with its JSON-pointer path.

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

mod client;
mod server;

pub use client::*;
pub use server::*;

/// Success envelope: `{ok: true, data, request_id}`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct Envelope<T> {
    pub ok: bool,
    pub data: T,
    pub request_id: String,
}

/// Structured error body.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ErrorBody {
    /// Stable code from the pinned `ApiErrorCode` table.
    pub code: String,
    pub message: String,
    /// Optional machine-readable details (e.g. `{path}` for a rejected key).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<Value>,
}

/// Error envelope: `{ok: false, error, request_id}`.
#[derive(Debug, Clone, Serialize, JsonSchema)]
pub struct ErrorEnvelope {
    pub ok: bool,
    pub error: ErrorBody,
    pub request_id: String,
}
