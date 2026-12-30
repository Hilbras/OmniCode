# 0030 — MCP remote transports, OAuth, list changes & conformance

Status: **0030a implemented 2026-12-30** — Streamable HTTP transport
(`crates/mcp/src/transport_http.rs`), egress streaming POST/DELETE helpers,
`ServerConfig::Http` wired through `McpClient::connect`, custom headers
and bearer env auth, session id persistence/delete, JSON/SSE response parsing,
timeouts, size caps, endpoint policy and error mapping. **0030b** (legacy SSE
transport + OAuth discovery/DCR/PKCE/refresh/revoke) and **0030c**
(`list_changed` refresh, elicitation fail-closed, resources/prompts shapes,
conformance matrix, TUI/CLI surfaces) remain planned (W2-15, W2-16).

## Requirements

### 0030a — Streamable HTTP transport

- R1. Streamable HTTP request path (`crates/mcp/src/transport_http.rs`,
  `crates/mcp/src/client.rs`): `ServerConfig::Http` creates an `HttpTransport`
  after `endpoint_policy`; `McpClient::connect` performs the `initialize`
  handshake and `notifications/initialized` notification. Each JSON-RPC
  request is a `POST` of a JSON-RPC 2.0 body through
  `omnicode_egress::EgressClient` with `Accept: application/json,
  text/event-stream`, `Content-Type: application/json`,
  `MCP-Protocol-Version: 2025-06-18`, configured custom headers and auth.
  `Legacy Sse` still returns a typed not-wired error until 0030b.
- R2. Session id: a non-empty `Mcp-Session-Id` response header (case-insensitive)
  is persisted on the transport and sent as `Mcp-Session-Id` on every later
  request/notification; `close()` takes the session id, sends one best-effort
  `DELETE` with the session header and a 5 s timeout, clears the session and is
  idempotent on repeated close.
- R3. Response modes: `post_streaming` returns status/headers plus either a
  capped text body or an SSE stream based on the response `Content-Type`
  (`text/event-stream`). JSON bodies may be a single JSON-RPC object or batch
  array; the response matching the request id is returned, JSON-RPC errors map
  to `McpError::Rpc`, unrelated/notification messages are queued
  (`HttpTransport::drain_notifications`, capped at 256), and a mismatched or
  empty body is a typed protocol error. SSE events are read incrementally;
  `[DONE]`/blank events are ignored, each event payload is JSON-RPC decoded,
  and a stream ending without the matching response is a typed protocol error.
- R4. Headers/auth (`remote_headers_with`/`remote_headers`): configured
  `headers` pass through after header-name/value validation (invalid entries
  are `McpError::Config`). When `bearer_token_env_var` is set, a missing,
  blank or whitespace-only env value is `McpError::Config` naming the variable;
  all case variants of a configured `Authorization` header are removed and
  `Authorization: Bearer <token>` is injected. Transport-owned headers
  (`accept`, `content-type`, `mcp-protocol-version`, `mcp-session-id`) are
  applied after custom headers.
- R5. Timeouts/cancel/limits: request timeouts wrap the complete POST + SSE
  read and map to `McpError::Timeout(timeout_ms)`; `startup_timeout_ms` is
  honored by `initialize` falling back to `tool_timeout_ms`; notifications use
  a 30 s timeout; close uses 5 s. JSON bodies are capped by the egress policy
  (`max_response_bytes`, 8 MiB default); SSE payloads enforce the same 8 MiB
  cumulative budget. Dropping the request future cancels the in-flight HTTP
  operation.
- R6. Endpoint policy and errors: private/loopback/link-local targets are
  refused by default (`McpError::Policy`); `allow_private_network = true`
  selects local egress policy and permits local HTTP. Credentials embedded in
  URLs are always rejected by egress and map to `McpError::Policy`. Egress
  failures map to typed `McpError` variants: `BodyTooLarge` →
  `Protocol`, `StreamStalled` → `Timeout`, HTTP status failures →
  `McpError::Http` (status + capped body excerpt), request failures →
  `Protocol`. `McpError` gains `Config(String)` and `Http(String)`.
- R7. Egress support (`crates/egress/src/http_stream.rs`,
  `client.rs`): `EgressClient::post_streaming` returns
  `HttpStreamResponse { status, headers, body: HttpStreamBody::Text | Sse }`
  using manual redirect/policy handling, size caps and SSE idle watchdog;
  `EgressClient::delete` sends a policy-checked DELETE request. Existing
  `post_sse` behavior is unchanged.
- R8. Tests (`crates/mcp/tests/http.rs`: 6): JSON round-trip with session id
  and single DELETE on close (header/accept/content-type/version/custom header
  assertions), SSE initialize + SSE tool response with notification/header
  propagation, direct transport notification queue/drain, bearer env header
  precedence/missing/blank/invalid header config matrix, slow startup and slow
  tool timeouts plus 401 HTTP error mapping, private-network refusal and
  credentials-in-URL refusal. Existing stdio/in-process/pool tests remain
  green.

### 0030b — Legacy SSE transport + OAuth flow

Planned as W2-15: GET legacy event stream with `endpoint` event/POST/reconnect
backoff/last-event-id, protected-resource/authorization-server discovery, DCR,
PKCE authorize URL + loopback redirect, token exchange/refresh/revoke, 0600
token store keyed by server URL, endpoint admission on every OAuth URL, browser
open/headless fallback and auth state surfacing.

### 0030c — list changes, elicitation fail-closed, conformance, surfaces

Planned as W2-16: `tools/list_changed`, `prompts/list_changed`,
`resources/list_changed` pool/registry refresh, ping, elicitation fail-closed
unless enabled + allowlisted, resources/prompts result shapes, TUI `/mcp`
connect/ping/auth/OAuth trigger, CLI `mcp` add/list/remove/test/enable/disable,
conformance fixture suite and honest known-gaps list.
