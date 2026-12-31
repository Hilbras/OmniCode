# 0025 — Local daemon (axum over UDS + loopback)

Status: **0025a implemented 2026-12-31** (`crates/daemon`, `crates/config/src/daemon.rs`,
`apps/cli/src/daemon_cmd.rs`) — skeleton, auth, admission, envelope and shutdown complete.
0025b–0025e (sessions/messages/prompts/WS, feed/contracts, config/models/providers, FS/terminals)
remain TODO.

Behavior reference: `.tmp/plan/archive/14-daemon.md`, opencode server semantics (rewritten, not ported).

## Requirements

### 0025a — Daemon skeleton, auth, admission, envelope, shutdown

- R1. Transports and private files: the daemon serves the same router on the Unix domain
  socket (`<home>/daemon.sock` by default; relative `[daemon].socket` resolves under `<home>`,
  absolute is used as-is) and on loopback TCP `[daemon].host:port` (`port = 0` picks an
  ephemeral port). The home directory is created/ensured `0700`, the socket file is `0600`,
  and UDS requests go through the same admission middleware as TCP
  (`tcp_and_uds_serve_the_same_api_and_files_are_private`,
  `configured_socket_path_and_allowed_hosts_are_honored`).
- R2. Per-start state files: `<home>/daemon.token` is written atomically `0600` with 32
  random bytes as 64 lowercase hex chars; `<home>/daemon.pid` is written atomically `0600`
  as `{pid, http, socket?, started_at_ms}` (`tcp_and_uds_serve_the_same_api_and_files_are_private`,
  `tokens_are_64_hex_chars_and_unique`).
- R3. Single instance: `daemon.lock` is held with an exclusive non-blocking `flock`; a
  second `start` on the same home returns `DaemonError::AlreadyRunning { address, pid }`
  populated from `daemon.pid` while the first keeps serving. Clean shutdown removes the
  socket, pid file and per-start token file, then releases the lock so a new daemon can
  start on the same home (`second_daemon_on_same_home_is_rejected_and_lock_releases_on_shutdown`).
- R4. Shutdown: `POST /api/v1/shutdown` requires the `admin` grant, returns `202` with
  `{shutting_down: true}` and stops both listeners gracefully; `RunningDaemon::wait_with_signals`
  also exits on SIGINT/SIGTERM. Shutdown closes TCP and UDS and removes the socket, pid and
  token files (`shutdown_route_requires_admin_and_stops_listeners_cleanly`,
  `wait_with_signals_returns_after_remote_shutdown`).
- R5. Auth matrix: every API route except `GET /`, `GET /healthz`, `GET /api/v1/health` and
  `POST /api/v1/auth/exchange` requires a credential (bearer token, `OMNICODE_PASSWORD`,
  session bearer or `omnicode_session` cookie); missing or invalid credentials return `401
  unauthorized`. Grants are ordered `read < interactive < admin`; `read` is required by
  `/api/v1/version`, `/api/v1/meta`, `/api/v2/meta` and `/api/v1/auth/session`; `interactive`
  by `/api/v1/auth/logout`; `admin` by `/api/v1/shutdown`; insufficient grant returns `403
  forbidden_grant` with a message naming the required grant
  (`unauthenticated_and_invalid_credentials_return_401_envelope`,
  `read_grant_can_read_but_not_logout_or_shutdown`,
  `interactive_default_grant_can_logout_and_is_revoked`, `grant_levels_and_parse`).
- R6. Secrets: the per-start token and optional password (`DaemonOptions::with_password` or
  `OMNICODE_PASSWORD`) are compared constant-time (length difference folded, no early exit);
  either root secret carries `admin` (`constant_time_eq_handles_equal_and_length_mismatch`,
  `password_acts_as_admin_and_exchange_never_grants_admin`).
- R7. Exchange and sessions: `POST /api/v1/auth/exchange` accepts `{token, grant?}`; grant
  defaults to `interactive` and may only be `read` or `interactive` — `admin` or any unknown
  string returns `400 invalid_request` with details `{field: "grant", allowed: ["read",
  "interactive"]}`. A wrong secret returns `401 unauthorized`. Success returns `{grant,
  identity}` (no session id or token in the body), `Set-Cookie:
  omnicode_session=<id>; Path=/; HttpOnly; SameSite=Strict; Max-Age=86400` and
  `Cache-Control: no-store`. The session id authenticates via cookie or bearer; logout
  requires `interactive`, revokes the session in memory and clears the cookie with
  `Max-Age=0`; a revoked cookie returns `401`
  (`read_grant_can_read_but_not_logout_or_shutdown`,
  `interactive_default_grant_can_logout_and_is_revoked`,
  `password_acts_as_admin_and_exchange_never_grants_admin`).
- R8. Client identity: `x-omnicode-client-id`, `x-omnicode-client-name`,
  `x-omnicode-client-version`, `x-omnicode-client-ui-mode` (`cli|web|desktop|mobile`) are
  validated as ASCII, ≤128 chars, no control characters, defaulting to
  `local/local/""/cli`. An invalid mode returns `400 invalid_request` with details
  `{field: "clientUiMode", allowed: [...]}`. Identity is stored with the exchanged session
  and reported by `/api/v1/meta` and `/api/v1/auth/session`
  (`client_identity_headers_are_parsed_and_invalid_values_rejected`).
- R9. Bootstrap page: `GET /` returns `200 text/html` with `Cache-Control: no-store`; it
  reads the token from `location.hash` (`#token=`), strips it with `history.replaceState`
  and POSTs it to `/api/v1/auth/exchange`. The page never embeds the daemon token or a token
  prefix (`bootstrap_page_serves_fragment_exchange_without_embedding_token`).
- R10. Host/Origin admission and CORS: `Host` is lowercased and must exactly match a loopback
  name with the bound port (`127.0.0.1`, `localhost`, `[::1]`), the non-loopback configured
  host, or an `allowed_hosts` entry; otherwise `403 host_not_allowed`. `Origin`, when present,
  must exactly match a loopback `http://` origin with the bound port or an `allowed_origins`
  entry; otherwise `403 origin_not_allowed`. Allowed origins receive
  `Access-Control-Allow-Origin` (echo), `Vary: Origin` and
  `Access-Control-Allow-Credentials: true`; an allowed preflight (`OPTIONS`) needs no
  credentials and returns `204` with allowed methods/headers and max-age `600`
  (`host_allowlist_is_exact_and_lowercase_only`,
  `origin_allowlist_and_cors_preflight_are_exact`).
- R11. Body limits: `[daemon].max_body_bytes` defaults to 2 MiB and must be > 0. A declared
  `Content-Length` over the limit is rejected early with `413 body_too_large` and details
  `{limit}`; a streaming/chunked body over the limit is also rejected `413 body_too_large`;
  a body exactly at the limit reaches the handler. JSON extractor rejections map to the
  envelope: `413` → `body_too_large`, `415` unsupported media type → `invalid_request`,
  malformed JSON or schema mismatch → `invalid_json`
  (`body_limit_returns_413_for_declared_and_streaming_oversize`,
  `invalid_json_and_content_type_map_to_structured_errors`).
- R12. Rate limiting: a token bucket is keyed by the BLAKE3 hash of the presented credential
  (or `anonymous`), with `rate_limit_per_second` refill and `rate_limit_burst` capacity;
  zero disables limiting. Exhaustion returns `429 rate_limited` with `Retry-After` ≥ 1
  seconds; different credentials and anonymous requests use independent buckets
  (`rate_limit_returns_429_with_retry_after_and_keys_by_credential`,
  `rate_limiter_bursts_then_refills`).
- R13. Request ids and fallbacks: `x-request-id` is echoed when it matches
  `[A-Za-z0-9._:-]{1,128}`, otherwise a fresh 16-hex id is generated; it is returned both as
  the `x-request-id` response header and in the envelope body for successes and errors.
  Unknown paths return `404 not_found` and unsupported methods `405 method_not_allowed`, both
  as error envelopes (`request_ids_are_echoed_or_generated_and_fallbacks_use_envelopes`,
  `request_id_validation`).
- R14. Envelope and routes: success is `{ok: true, data, request_id}`, error is `{ok: false,
  error: {code, message, details?}, request_id}` with the pinned code/status table in
  `ApiErrorCode` (unauthorized 401; forbidden_grant/host_not_allowed/origin_not_allowed 403;
  rate_limited 429; body_too_large 413; invalid_request/invalid_json 400; not_found 404;
  method_not_allowed 405; internal 500). Public health is available at `/healthz` and
  `/api/v1/health` (`{status: "ok", service: "omnicode-daemon"}`); `/api/v1/version` returns
  `{package, protocol, wire}`; `/api/v1/meta` returns version, `{api: {v1: true, v2: true}}`,
  home, identity, grant, credential and `started_at_ms`; `/api/v2/meta` is the v2 routing
  skeleton returning `{api_version: "v2", version}` (`error_code_table_is_pinned`,
  `trigger_wakes_waiters_and_latches`,
  `version_meta_and_v2_skeleton_report_protocol_and_identity`).
- R15. Configuration: `[daemon]` (host `127.0.0.1`, port `0`, socket unset, allowed_hosts [],
  allowed_origins [], max_body_bytes 2 MiB, rate_limit_per_second 50, rate_limit_burst 100)
  rejects unknown keys, merges non-default values from higher layers, is replaced wholesale
  by managed policy, and is omitted from serialized config when default
  (`defaults_parse_and_reject_unknown_keys`, `layer_merge_and_config_roundtrip`).
- R16. CLI: hidden `omnicode daemon [--host H] [--port P]` runs the daemon in the foreground;
  `omnicode web [--host H] [--port P] [--no-open]` starts the daemon or attaches to a running
  instance (reading `<home>/daemon.token`), prints `http`, `socket`, `token_file` and the
  bootstrap URL (`http://<addr>/#token=<token>`), opens a browser unless `--no-open` or
  `OMNICODE_NO_BROWSER=1`, and waits for signals when it started the daemon
  (`daemon_hidden_and_web_help_parse`, `web_with_empty_host_fails_without_starting`).

## Tests

- `crates/daemon/src/{auth,admission,error,shutdown}.rs` unit tests (7): constant-time compare,
  64-hex unique tokens, grant order/parse, request-id validation, token-bucket refill/burst,
  pinned error code table, shutdown latch/wakeup.
- `crates/daemon/tests/auth.rs` (6): 401 matrix, read-grant limits, interactive logout/revoke,
  password/admin and exchange grants, client identity validation, bootstrap fragment page.
- `crates/daemon/tests/admission.rs` (7): Host allowlist, Origin/CORS/preflight, body limits
  (declared + chunked), JSON/content-type mapping, rate limiting, request ids/fallbacks,
  version/meta/v2 skeleton.
- `crates/daemon/tests/lifecycle.rs` (5): TCP+UDS parity and private file modes, second
  instance/restart lock release, admin shutdown via route + cleanup, `wait_with_signals`
  remote shutdown, configured socket/allowed_hosts.
- `crates/config/src/daemon.rs` (2): defaults/unknown-key rejection, layer merge + config
  round-trip.
- `apps/cli/tests/daemon_cli.rs` (2): hidden `daemon` / visible `web` help surface, empty-host
  startup error path.

## Out of scope

- 0025b–e: sessions/messages/prompts/WS event feed/approvals/questions, generated OpenAPI/TS
  contracts, config/providers/skills/tools/MCP routes, FS/terminals/uploads/debug routes.
- TLS termination, remote (non-loopback) exposure policy and mDNS discovery; the server speaks
  plaintext HTTP and is loopback-only by default.
- Durable session storage for browser sessions (sessions are per-daemon in memory).
