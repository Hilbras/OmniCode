# 0030 — MCP remote transports, OAuth, list changes & conformance

Status: **0030a and 0030b implemented 2026-12-30** — Streamable HTTP transport
(`crates/mcp/src/transport_http.rs`), legacy SSE transport
(`transport_sse.rs` + `transport_sse_shared.rs`), interactive OAuth
authorization-code/PKCE flow with loopback callback, discovery, DCR, token
store, refresh, revoke and transport auth wiring (`oauth.rs`, `oauth_metadata.rs`,
`oauth_flow.rs`, `oauth_token.rs`), egress streaming GET/POST/DELETE helpers,
`ServerConfig::Http/Sse` wired through `McpClient::connect`, headers/bearer env
auth, session id persistence/delete, JSON/SSE response parsing, timeouts, size
caps, endpoint policy and error mapping. **0030c** (`list_changed` refresh,
elicitation fail-closed, resources/prompts shapes, conformance matrix, TUI/CLI
surfaces) remains planned (W2-16).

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

### 0030b — Legacy SSE transport + OAuth flow

Implemented as W2-15 (2026-12-30).

- R9. Legacy SSE transport (`crates/mcp/src/transport_sse.rs`,
  `transport_sse_shared.rs`, `client.rs`): `ServerConfig::Sse` passes endpoint
  policy + URL admission, opens `GET` through `EgressClient::get_streaming`
  with `Accept: text/event-stream`/`Cache-Control: no-cache` and configured
  auth/custom headers, and waits (startup timeout) for an `endpoint` event.
  Relative endpoint data is resolved against the SSE URL; endpoints must be
  http(s), pass endpoint admission and reject credentials. JSON-RPC requests
  POST to the advertised endpoint with JSON headers; 2xx responses deliver the
  JSON-RPC result over SSE `message` events matching the pending id (JSON-RPC
  errors map to `McpError::Rpc`, server notifications queue for
  `drain_notifications`). Non-SSE responses, malformed endpoint events and a
  stream ending before the endpoint event return typed errors. `close()` is
  idempotent, aborts the reader and fails pending requests with `Closed`.
- R10. SSE reconnect (`transport_sse.rs`): when the stream ends or errors after
  startup, the reader reconnects with exponential backoff
  (`SSE_RECONNECT_BASE_MS` 200 ms doubling to `SSE_RECONNECT_MAX_MS` 5 s,
  reset when a message event arrives); the last SSE `id:` is sent as
  `Last-Event-ID` on reconnect and pending requests complete after reconnect.
  `SseEvent` now carries `id: Option<String>` decoded from `id:` fields.
- R11. OAuth token store (`crates/mcp/src/oauth.rs`): `OAuthStore` persists
  `<home>/oauth/mcp.json` (`OMNICODE_HOME` or `$HOME/.omnicode`) keyed by
  canonical server URL (fragment removed). Entries hold server/resource/issuer,
  discovered endpoints, client id/secret, redirect URI, scope, token bundle
  (`access_token`, optional `refresh_token`/`expires_at`/`scope`/`token_type`)
  and `updated_at`. Writes are atomic (temp + fsync + rename) with file mode
  0600 and directory 0700; missing files read empty and corrupt JSON is a typed
  error. `OAuthStore::status` / `oauth_status` expose
  `OAuthStatus { has_tokens, has_refresh_token, expired, expires_at, client_id }`
  without token material; the legacy `TokenStore` shim remains.
- R12. OAuth discovery, DCR and PKCE (`oauth_metadata.rs`, `oauth_flow.rs`):
  protected-resource metadata discovery tries the path-specific
  `/.well-known/oauth-protected-resource<path>` then the origin root (RFC
  9728), follows `authorization_servers` (or accepts direct
  authorization-server fields), and fetches `/.well-known/oauth-authorization-server`
  falling back to `/.well-known/openid-configuration` (RFC 8414). Every
  discovered URL (resource/issuer, authorization, token, registration,
  revocation) is admitted for http(s) scheme, private-network policy and no
  embedded credentials before use. Dynamic client registration POSTs a public
  client (`redirect_uris`, `grant_types: authorization_code+refresh_token`,
  `response_types: code`, `token_endpoint_auth_method: none`) and parses
  `client_id` plus optional `client_secret`. PKCE uses a random 32-byte
  base64url verifier and S256 SHA-256 challenge; state is 16 random bytes
  base64url. The authorization URL carries `response_type=code`, client id,
  redirect URI, state, challenge, S256 method and the resource indicator.
- R13. Interactive loopback flow (`oauth_flow.rs`): `begin_login` admits the
  server URL, binds a `127.0.0.1:0` loopback `/callback` listener, runs
  discovery/registration and returns a `PendingLogin` with authorization URL,
  redirect URI and state. `wait(timeout)` accepts the callback (ignoring other
  paths with 404), validates `state`, handles `error`/missing `code` with
  typed `OAuth` errors, responds `200` on success, then exchanges the code via
  form POST (`grant_type=authorization_code`, code, redirect URI, client id,
  client secret, `code_verifier`, resource), parses token response
  (`expires_in` → absolute `expires_at`, preserves scope/type) and writes the
  store entry. `login_oauth` opens the browser via `open`/`xdg-open` when
  requested or prints the authorization URL to stderr as the headless
  fallback, then waits with the configured timeout.
- R14. Token lifecycle (`oauth_token.rs`): `ensure_valid_token` returns the
  stored access token when valid (60 s skew) and refreshes an expired token
  exactly once when a refresh token is stored (POST `grant_type=refresh_token`
  + client id/secret/resource), preserving the prior refresh token when the
  server omits it and saving the updated entry atomically. Missing tokens and
  expired-without-refresh return typed `McpError::OAuth` errors with a login
  hint. `revoke_oauth_token` removes the local entry and POSTs `token` +
  `token_type_hint` (+ client id) to the revocation endpoint, mapping non-2xx
  to a typed OAuth error. `McpError::OAuth(String)` was added.
- R15. Transport OAuth wiring (`client.rs`): `McpClient::connect_with_oauth_store`
  (and `connect` defaulting to the standard store path) resolves `auth = "oauth"`
  headers for HTTP/SSE before transport creation unless
  `bearer_token_env_var` is set: it calls `ensure_valid_token`, replaces any
  case variant of `Authorization` and injects `Bearer <token>`. An expired
  stored token therefore refreshes once before the first MCP request; valid
  tokens are reused without refresh. `McpClient::oauth_status()` surfaces the
  token status for OAuth-configured clients. Legacy SSE inherits the same
  header/auth and endpoint admission path.
- R16. Tests: `crates/mcp/tests/sse.rs` (3: endpoint/POST round-trip/close,
  reconnect with `Last-Event-ID`, bad-stream/malformed endpoint/policy
  errors), `oauth_flow.rs` (2: discovery/DCR/PKCE/loopback/exchange/0600
  store/status/refresh-once/revoke/missing-token matrix, private/credential/
  metadata URL policy refusals), `oauth_transport.rs` (1: stored token use,
  expired refresh once, persisted refresh, status and no second refresh);
  `crates/mcp/tests/sse_support` and `oauth_support` mock servers; mcp crate
  33 tests; workspace total 1266 tests remain green.

### 0030c — list changes, elicitation fail-closed, conformance, surfaces

Planned as W2-16: `tools/list_changed`, `prompts/list_changed`,
`resources/list_changed` pool/registry refresh, ping, elicitation fail-closed
unless enabled + allowlisted, resources/prompts result shapes, TUI `/mcp`
connect/ping/auth/OAuth trigger, CLI `mcp` add/list/remove/test/enable/disable,
conformance fixture suite and honest known-gaps list.
