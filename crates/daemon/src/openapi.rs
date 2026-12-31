//! OpenAPI 3.1 document generated from the Rust route table and the typed
//! request/response models. Never hand-edited: `omnicode daemon schema`
//! regenerates `specs/daemon/openapi.json` and `--check` fails on drift.

use omnicode_protocol::{PROTOCOL_VERSION, WIRE_VERSION};
use schemars::JsonSchema;
use schemars::generate::{SchemaGenerator, SchemaSettings};
use serde_json::{Map, Value, json};

use crate::auth::Grant;
use crate::contract::ErrorEnvelope;
use crate::error::ApiErrorCode;
use crate::openapi_routes::routes;

/// Registers a type in the component schemas and returns its `$ref`.
pub type Register = fn(&mut SchemaGenerator) -> Value;

/// `Register` for `T`.
pub fn register<T: JsonSchema>(generator: &mut SchemaGenerator) -> Value {
    serde_json::to_value(generator.subschema_for::<T>()).unwrap_or(Value::Null)
}

/// Who may call a route.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    Public,
    Grant(Grant),
}

/// One REST route as declared for the document.
#[derive(Clone, Copy)]
pub struct RouteSpec {
    pub method: &'static str,
    pub path: &'static str,
    pub summary: &'static str,
    pub access: Access,
    pub success: u16,
    pub body: Option<Register>,
    pub query: Option<Register>,
    /// `data` model of the success envelope; `None` for non-JSON responses.
    pub response: Option<Register>,
    /// A second success response (status, model), e.g. `prompt` with `wait`.
    pub alt: Option<(u16, Register)>,
    /// Error statuses beyond the standard set derived from the route shape.
    pub errors: &'static [u16],
}

impl RouteSpec {
    /// Every error status this route can return (standard set + extras).
    pub fn statuses(&self) -> Vec<u16> {
        let mut out = vec![429, 500];
        if !matches!(self.access, Access::Public) {
            out.extend([401, 403]);
        }
        if self.body.is_some() {
            out.extend([400, 413]);
        }
        if self.path.contains('{') {
            out.push(404);
        }
        out.extend_from_slice(self.errors);
        out.sort_unstable();
        out.dedup();
        out
    }
}

/// The complete OpenAPI document.
pub fn document() -> Value {
    let mut generator = SchemaSettings::draft2020_12().into_generator();
    register::<ErrorEnvelope>(&mut generator);
    let mut paths: Map<String, Value> = Map::new();
    for route in routes() {
        let operations = paths
            .entry(route.path.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if let Some(operations) = operations.as_object_mut() {
            operations.insert(route.method.to_string(), operation(&mut generator, route));
        }
    }
    let schemas = Value::Object(generator.take_definitions(true));
    json!({
        "openapi": "3.1.0",
        "info": {
            "title": "OmniCode local daemon",
            "version": env!("CARGO_PKG_VERSION"),
            "description": "Local HTTP + WebSocket daemon (spec 0025). Success is `{ok: true, data, request_id}`; failure is `{ok: false, error: {code, message, details?}, request_id}`. Unknown body keys are rejected with the offending key path in `details.path`.",
            "x-protocol-version": PROTOCOL_VERSION,
            "x-wire-version": WIRE_VERSION,
        },
        "servers": [{
            "url": "http://127.0.0.1:{port}",
            "description": "Loopback TCP listener. The same router is served on the Unix socket `<home>/daemon.sock`; `omnicode web` prints the bound port.",
            "variables": { "port": { "default": "0", "description": "Ephemeral unless `[daemon].port` is set" } },
        }],
        "security": [{ "bearerAuth": [] }, { "cookieAuth": [] }],
        "tags": TAGS.iter().map(|(name, description)| json!({"name": name, "description": description})).collect::<Vec<_>>(),
        "paths": rebase(Value::Object(paths)),
        "components": {
            "securitySchemes": {
                "bearerAuth": { "type": "http", "scheme": "bearer", "description": "Per-start token (`<home>/daemon.token`, admin grant) or an exchanged session id (read/interactive grant)." },
                "cookieAuth": { "type": "apiKey", "in": "cookie", "name": "omnicode_session", "description": "Session cookie set by `POST /api/v1/auth/exchange` (read/interactive grant)." },
            },
            "responses": error_responses(),
            "schemas": rebase(schemas),
        },
        "x-error-codes": error_codes(),
    })
}

const TAGS: &[(&str, &str)] = &[
    ("meta", "Health, versions, metadata and shutdown"),
    ("auth", "Token exchange, session inspection and logout"),
    (
        "sessions",
        "Session lifecycle, paging, prompts, queue and writer lease",
    ),
    ("approvals", "Pending tool approvals"),
    ("questions", "Pending user questions"),
    (
        "websocket",
        "WebSocket ticket (see asyncapi.json for the frame protocol)",
    ),
];

fn operation(generator: &mut SchemaGenerator, route: &RouteSpec) -> Value {
    let mut parameters: Vec<Value> = route
        .path
        .split('/')
        .filter(|segment| segment.starts_with('{') && segment.ends_with('}'))
        .map(|segment| {
            json!({
                "name": segment.trim_matches(['{', '}']),
                "in": "path",
                "required": true,
                "schema": { "type": "string" },
            })
        })
        .collect();
    parameters.extend(query_parameters(generator, route.query));
    let mut responses = Map::new();
    match route.response {
        Some(model) => {
            responses.insert(
                route.success.to_string(),
                json!({
                    "description": "Success envelope",
                    "content": { "application/json": { "schema": envelope(model(generator)) } },
                }),
            );
        }
        None => {
            responses.insert(
                route.success.to_string(),
                json!({
                    "description": route.summary,
                    "content": { "text/html": { "schema": { "type": "string" } } },
                }),
            );
        }
    }
    if let Some((status, model)) = route.alt {
        responses.insert(
            status.to_string(),
            json!({
                "description": "Success envelope (synchronous variant)",
                "content": { "application/json": { "schema": envelope(model(generator)) } },
            }),
        );
    }
    for status in route.statuses() {
        responses.insert(
            status.to_string(),
            json!({ "$ref": format!("#/components/responses/{}", response_name(status)) }),
        );
    }
    let mut operation = json!({
        "operationId": operation_id(route),
        "summary": route.summary,
        "tags": [tag(route.path)],
        "responses": responses,
    });
    if !parameters.is_empty() {
        operation["parameters"] = Value::Array(parameters);
    }
    if let Some(body) = route.body {
        operation["requestBody"] = json!({
            "required": true,
            "content": { "application/json": { "schema": body(generator) } },
        });
    }
    match route.access {
        Access::Public => operation["security"] = json![{}],
        Access::Grant(required) => operation["x-required-grant"] = json!(required.as_str()),
    }
    operation
}

fn envelope(data: Value) -> Value {
    json!({
        "type": "object",
        "required": ["ok", "data", "request_id"],
        "properties": {
            "ok": { "type": "boolean", "const": true },
            "data": data,
            "request_id": { "type": "string" },
        },
    })
}

/// Expand a registered query struct into OpenAPI `query` parameters.
fn query_parameters(generator: &mut SchemaGenerator, query: Option<Register>) -> Vec<Value> {
    let Some(query) = query else {
        return Vec::new();
    };
    let reference = query(generator);
    let name = reference["$ref"]
        .as_str()
        .and_then(|r| r.rsplit('/').next())
        .unwrap_or_default()
        .to_string();
    let Some(definition) = generator.definitions().get(&name).cloned() else {
        return Vec::new();
    };
    let required = definition["required"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    definition["properties"]
        .as_object()
        .map(|properties| {
            properties
                .iter()
                .map(|(key, schema)| {
                    json!({
                        "name": key,
                        "in": "query",
                        "required": required.iter().any(|r| r == key),
                        "schema": non_null(schema.clone()),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Strip `null` from optional (`Option<T>`) parameter schemas.
fn non_null(mut schema: Value) -> Value {
    if let Some(types) = schema.get("type").and_then(Value::as_array).cloned() {
        let kept: Vec<Value> = types.into_iter().filter(|t| t != "null").collect();
        if let [single] = kept.as_slice() {
            return non_null(single.clone());
        }
        if !kept.is_empty() {
            schema["type"] = Value::Array(kept);
        }
    }
    if let Some(any) = schema.get("anyOf").and_then(Value::as_array).cloned() {
        let kept: Vec<Value> = any.into_iter().filter(|v| v["type"] != "null").collect();
        if let [single] = kept.as_slice() {
            return single.clone();
        }
    }
    schema
}

/// Point `$defs` references at `components.schemas`.
fn rebase(value: Value) -> Value {
    let text = serde_json::to_string(&value).unwrap_or_else(|_| "null".into());
    serde_json::from_str(&text.replace("#/$defs/", "#/components/schemas/")).unwrap_or(Value::Null)
}

fn operation_id(route: &RouteSpec) -> String {
    let path = route
        .path
        .trim_start_matches('/')
        .replace(['/', '{', '}'], "_");
    format!("{}_{}", route.method.to_uppercase(), path)
}

fn tag(path: &str) -> &str {
    match path {
        "/" | "/healthz" | "/api/v1/health" | "/api/v1/version" | "/api/v1/meta"
        | "/api/v1/shutdown" => "meta",
        p if p.starts_with("/api/v1/auth") => "auth",
        p if p.contains("approvals") => "approvals",
        p if p.contains("questions") => "questions",
        p if p.contains("/ws/") => "websocket",
        p if p.contains("sessions") => "sessions",
        _ => "meta",
    }
}

fn response_name(status: u16) -> &'static str {
    match status {
        400 => "BadRequest",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "NotFound",
        409 => "Conflict",
        413 => "PayloadTooLarge",
        415 => "UnsupportedMediaType",
        429 => "RateLimited",
        _ => "Internal",
    }
}

fn error_responses() -> Value {
    let mut out = Map::new();
    for status in [400u16, 401, 403, 404, 409, 413, 415, 429, 500] {
        let codes: Vec<&str> = ApiErrorCode::ALL
            .iter()
            .filter(|code| code.status().as_u16() == status)
            .map(|code| code.as_str())
            .collect();
        let mut description = codes.join(", ");
        if status == 415 {
            description = "unsupported media type (expected application/json)".into();
        }
        let mut response = json!({
            "description": format!("Error envelope: {description}"),
            "content": { "application/json": { "schema": { "$ref": "#/components/schemas/ErrorEnvelope" } } },
        });
        if status == 429 {
            response["headers"] = json!({
                "Retry-After": { "schema": { "type": "integer" }, "description": "Seconds until the bucket refills" }
            });
        }
        out.insert(response_name(status).to_string(), response);
    }
    Value::Object(out)
}

fn error_codes() -> Value {
    let mut out = Map::new();
    for code in ApiErrorCode::ALL {
        out.insert(
            code.as_str().to_string(),
            json!({ "status": code.status().as_u16() }),
        );
    }
    Value::Object(out)
}
