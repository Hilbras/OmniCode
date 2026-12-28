//! Version constants. Bump only with an upcaster in the kernel.

/// Semantic version of the public protocol surface (REST/WS/tool schemas).
pub const PROTOCOL_VERSION: &str = "0.1.0";

/// On-disk `wire.jsonl` record format version.
pub const WIRE_VERSION: u8 = 1;
