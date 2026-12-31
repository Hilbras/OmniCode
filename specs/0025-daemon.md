# 0025 — Local daemon (axum over UDS + loopback)

Status: **0025a–0025d implemented 2026-12-31** (`crates/daemon`, `crates/config/src/{daemon.rs,layered.rs}`,
`crates/mcp/src/config_file.rs`, `apps/cli/src/daemon_cmd.rs`,
`crates/sdk/src/{harness.rs,session_archive.rs,session_log.rs}`, generated `specs/daemon/*`) —
skeleton, auth, admission, envelope, shutdown, sessions/messages/prompts, WS event stream,
multi-client writer lease, approvals/questions, encode-once event feed, generated contracts,
cassette harness, layered config, providers/models, skills, tools and MCP routes are complete.
0025e surfaces (FS, workspaces, uploads, search, memory, tasks, cron, history, plugins, GUI state, connections, gated debug) are done in `specs/0025e-surfaces.md`; terminal routes wait for the PTY service (0054).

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
  `ApiErrorCode` (unauthorized 401; forbidden_grant/host_not_allowed/origin_not_allowed and
  `managed_policy` 403; rate_limited 429; body_too_large 413; invalid_request/invalid_json 400;
  not_found 404; method_not_allowed 405; conflict/session_busy 409; internal 500). Public health is available at `/healthz` and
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

### 0025b — Sessions, messages, prompts, WS events, multi-client, approvals/questions

- R17. Session CRUD (`crates/daemon/src/routes/sessions.rs`, `service/sessions.rs`):
  `GET /api/v1/sessions` (read; optional `include_archived`, `limit` ≥ 1) returns
  `{sessions}` with each `SessionMeta` plus `archived`; `POST /api/v1/sessions` (interactive)
  accepts `{title?, work_dir?}` and returns `201 {session}`; `GET /api/v1/sessions/{id}`
  returns the view (meta + `archived`, `last_seq`, `permission_mode`, `plan_mode`,
  `prompt_running`, `profile`, `lease`); `PATCH` accepts `title`, `profile`, `agent_file`
  (requires `profile`), `model`, `permission_mode` (validated), `plan_mode`; `DELETE` removes
  the session directory and returns `{deleted}` (unknown → `404 not_found`); `POST
  /sessions/{id}/fork` `{at_seq?}`, `POST /sessions/{id}/undo` `{seq}`, `GET
  /sessions/{id}/export?include_history=`, `POST /sessions/import {document}`. Unknown body
  keys are rejected (`invalid_request`/`invalid_json`) and every session id shares one cached
  `SessionHandle` (`session_lifecycle_routes_patch_fork_undo_export_import_delete`).
- R18. Archive/restore: archive/restore appends a durable `note {archived, archived_at}` event
  (SDK `SessionHandle::set_archived` / `is_archived` / `Harness::session_is_archived`) and
  returns `{session, event}`. `POST /api/v1/sessions/{id}/{archive,restore}` and
  `POST /api/v2/sessions/{id}/{archive,restore}` work identically; `GET /api/v2/sessions`
  lists sessions like v1; archived sessions are hidden from lists unless
  `include_archived=true` (`archive_restore_hides_and_shows_sessions_in_v1_and_v2`).
- R19. Paged transcript and events (`routes/messages.rs`, `routes/events.rs`): `GET
  /api/v1/sessions/{id}/messages` (alias `/transcript`) takes `after_seq` (exclusive) and
  `limit` (default 100, max 500) and returns `{entries, next_after, has_more, last_seq}`
  where each entry has `seq, kind, role (user|assistant|tool|system), ts, text, payload` for
  conversational events (`prompt_submitted`, `prompt_steered`, `steer_delivered`,
  `assistant_message`, `tool_call`, `tool_result`, `approval_decided`, `note`,
  `compaction_applied`, `budget_reached`). `GET /sessions/{id}/events` takes `after`, `limit`
  (default 200, max 1000) and comma-separated `kinds` and returns raw `SdkEvent`s plus
  `next_after`, `has_more`, `last_seq`. `limit=0` and unknown query keys return `400
  invalid_request` (`messages_and_events_are_paged_with_cursors`).
- R20. Prompt/steer/cancel/queue (`routes/prompts.rs`, `service/sessions_actions.rs`): `POST
  /sessions/{id}/prompt {text, wait?}` (interactive) rejects empty text, runs the prompt on a
  worker thread with the shared handle, returns `202 {accepted, session_id}` by default (events
  stream over WS) or `200 {turn}` when `wait=true`. `POST /steer {text}` maps SDK
  `prompt_not_found` to `409 conflict` when no turn is active; `POST /cancel` records the
  durable `note {cancel_requested: true}` event; `POST /queue {text, item_id?}` admits a durable
  `InboxDraft::queue` item (`item_id` matches `[A-Za-z0-9._-]{1,128}` and is never `.`/`..`),
  returning `{session_id, admission: {item, duplicate, wake, enqueued_event}}` where retrying
  the same item id is `duplicate: true` with no new event. Read-grant sessions can read but get
  `403 forbidden_grant` on mutations (`prompt_async_queue_steer_cancel_and_grant_checks`).
- R21. Writer lease: `POST /sessions/{id}/lease` (interactive) returns `{session_id, lease:
  {lease_id, client_id, expires_at_ms}}` bound to the request `client_id` with a 30 s TTL
  (re-acquire by the same client refreshes it); another client gets `409 session_busy` on
  acquire and on prompt. `DELETE /sessions/{id}/lease` releases only for the holder (`409
  conflict` for other clients, `{released:false}` when none); the session view exposes the
  active lease. The lease plus the per-session active-prompt flag enforce one writer while any
  number of clients observe (`writer_lease_blocks_other_clients_and_releases`,
  `two_clients_observe_and_single_writer_lease_applies`).
- R22. WebSocket handshake (`routes/ws.rs`): `POST /api/v1/ws/ticket` (read) issues a
  single-use `wt-…` ticket valid for 30 s; `GET /ws?ticket=…` upgrades to WebSocket, and
  bearer/session cookie auth also upgrades directly. Reused/unknown/expired/absent credentials
  return `401 unauthorized` before upgrade. `{"type":"ping","id":…}` returns `{"type":"pong",
  "id":…}`; malformed JSON, unknown frame types and unsupported binary frames return `{"type":
  "error","code","message"}` error frames without closing the connection
  (`ticket_handshake_is_single_use_and_direct_bearer_connects`,
  `ws_frame_errors_and_read_grant_permissions`).
- R23. WS subscriptions and cursor replay: `{"type":"subscribe","session_id","after","kinds"?}`
  registers a `SessionHandle::log_after(after, follow=true)` subscription, replies
  `{"type":"subscribed","session_id","after","watermark","replay_count","following":true}`,
  sends replay `{"type":"event","session_id","event":SdkEvent}` frames (`seq > after`) plus a
  `log_sync` marker at the watermark, then streams live events (durable `seq > watermark` and
  ephemeral `seq == 0`) in order; `{"type":"unsubscribe","session_id"}` stops the forwarder and
  replies `unsubscribed`. Reconnecting with `after = last seen seq` replays only newer events
  with no duplicates; unknown session ids return a `not_found` error frame
  (`session_lifecycle_over_http_to_ws_and_reconnect_by_seq`).
- R24. Multi-client and backpressure: two WS clients subscribed to the same session both
  receive live events and approval/question broadcasts; each connection has a bounded 256-frame
  queue and is dropped when a try-send fails (slow consumer), while approval/question
  broadcasts only go to connections with at least the `interactive` grant
  (`two_clients_observe_and_single_writer_lease_applies`).
- R25. Approvals/questions broker (`service/broker*.rs`, `routes/{approvals,questions}.rs`):
  `Broker::approval` broadcasts `approval_request` to interactive connections and blocks until
  the first response (`approve`/`allow`, `allow_session`, `deny`) removes the pending request;
  later responses return `409 conflict` (`RespondError::Conflict`), unknown ids `404 not_found`.
  A timeout (default 300 s; configurable for unit tests) resolves with deny and broadcasts
  `approval_resolved {timed_out:true}`; with no interactive connection the handler denies
  immediately. `Broker::question` broadcasts `question_request`, resolves first answer or
  dismissal (`question_resolved {dismissed, answers, decided_by}`), falls back to
  `QuestionAnswer::Unsupported`/`Dismissed`; `ask_question_recorded` records answered/dismissed
  results as a durable `note {question_answered: {tool_call_id, answers, dismissed}}`. Approval
  verdicts (`AllowSession`) are returned to the agent loop, which records the durable
  `approval_decided` fingerprint consumed by `SessionHandle::session_approved_fingerprints`;
  deleting a session denies pending approvals and cancels pending questions
  (`approval_round_trip_over_ws_first_decision_wins`,
  `approval_without_interactive_clients_denies_immediately`,
  `question_round_trip_records_answers_and_dismissal`,
  `approval_without_clients_denies_and_round_trip_first_wins`,
  `approval_timeout_denies_and_broadcasts_resolution`,
  `question_round_trip_dismissal_and_no_client_fallback`,
  `cancel_session_denies_pending_requests_for_that_session_only`).
- R26. Errors: `ApiErrorCode` adds `conflict` (409) and `session_busy` (409); SDK errors map to
  `404 not_found` (`session_not_found`), `409 conflict` (`session_exists`, `import_conflict`,
  `message_conflict`, `inbox_conflict`, `prompt_not_found`, `invalid_state`), `400
  invalid_request` (`config_error`) and `500 internal` otherwise
  (`error_code_table_is_pinned`).

### 0025c — Event feed (encode once), generated contracts, recorder/simulation

- R27. Encode-once feed (`crates/daemon/src/feed.rs`): every session runtime registers one
  bufferless SDK log listener (`SessionHandle::add_log_listener`) that publishes into the
  server-scoped `EventFeed`; a published event is filtered (internal kinds: the `internal_`
  prefix plus the pinned `INTERNAL_KINDS` table), encoded exactly once into an immutable
  `EncodedFrame` (the typed `event` frame as JSON) and offered without ever blocking to each
  subscribed connection's bounded queue (`FEED_QUEUE_CAPACITY = 4096`). Nothing is encoded while
  a session has no subscribers, there is no location filtering on the feed, and a `kinds`
  filter is applied from frame metadata (ephemeral `seq == 0` events always pass)
  (`publish_encodes_once_and_shares_the_frame`, `nothing_is_encoded_without_subscribers`,
  `internal_events_never_reach_a_queue`, `kind_filter_always_passes_ephemeral_events`,
  `publication_does_not_block_on_a_stuck_publisher`).
- R28. Catch-up and capacity: `subscribe` registers with the feed in buffering mode first, replays
  durable history (`seq > after`) directly on the socket, emits one `log_sync` marker, then
  `release(watermark)` hands the buffered live frames (`seq == 0` or `seq > watermark`) to the
  bounded queue — gap-free and duplicate-free. Replay, the marker, pongs, acks and broker
  broadcasts never consume event-queue capacity (control path); no thread is spawned per
  subscription (`catch_up_buffer_respects_the_replay_watermark`,
  `prompt_flow_cassette_replays_exactly`).
- R29. Overflow eviction: a connection whose queue is full is removed from the feed at once and
  failed with `SubscriberOverflowError { subscriber, session_id, capacity }`; accepted frames
  drain first, then the client receives `{"type":"error","code":"subscriber_overflow"}` and the
  socket is closed, while other subscribers and the publishing thread continue unaffected.
  `DaemonOptions::with_feed_capacity` shrinks the queue for tests
  (`overflow_evicts_only_the_slow_subscriber`, `release_fails_when_the_queue_is_already_full`,
  `slow_websocket_subscriber_is_evicted_and_fast_one_keeps_receiving`).
- R30. Typed wire contract (`crates/daemon/src/contract/{mod,client,server}.rs`): server frames
  serialize from `ServerFrame` (pong, subscribed, unsubscribed, event, error,
  approval_request/resolved, question_request/resolved) and client frames parse into
  `ClientFrame`; unknown keys are rejected before parsing with an `error` frame carrying `path`,
  the JSON pointer of the offender (RFC 6901 escapes), a missing or mistyped field is named the
  same way (from serde's message or the property schema), and the connection stays open. `approval_response` and
  `approval_id` remain accepted aliases; the allowed-key table is pinned against the frame
  struct schemas (`client_frames_parse_or_name_the_offending_key`,
  `client_key_table_matches_frame_structs`,
  `ws_client_frames_reject_unknown_keys_with_path_and_stay_open`).
- R31. Generated contracts: hidden `omnicode daemon schema [--out DIR] [--check]`
  (`omnicode_daemon::schema::write_or_check`) renders, from the Rust types with schemars
  (utoipa removed), `specs/daemon/openapi.json` (OpenAPI 3.1: every REST route with its grant,
  typed body/query/response models, standard error responses and the error-code table),
  `asyncapi.json` (AsyncAPI 2.6: both frame directions with `type` discriminators), `client.ts`
  (frame interfaces + `ClientFrame`/`ServerFrame` unions) and `client-http.ts` (response models,
  `Envelope<T>`, `ErrorEnvelope`). `--check` fails naming each stale file; generated files are
  never hand-edited and the two JSON documents are exempt from the 400-line guard
  (`generated_contract_files_are_current`, `openapi_lists_every_route_and_every_error_code`,
  `asyncapi_and_typescript_cover_every_frame`).
- R32. Response models (`crates/daemon/src/models.rs`): typed response models are the OpenAPI
  schema source; a contract test deserializes each live response into its model so the document
  cannot drift from the wire (`typed_response_models_match_live_responses`).
- R33. Recorder/simulation harness: `tests/common/cassette.rs` records scripted HTTP + WS
  exchanges into deterministic JSON cassettes with redaction (`<token>`, `<home>`, `<ticket>`,
  `<session:n>`, `<ts>`, `<hash>`, `<request_id>`…), `tests/common/sim.rs` drives scripted flows
  and records them, `tests/fixtures/prompt-flow.json` is committed and replayed exactly, and
  `OMNICODE_DAEMON_RECORD=1` re-records; drift names the first diverging step
  (`prompt_flow_cassette_replays_exactly`, `cassette_drift_names_the_first_diverging_step`,
  `redactor_hides_tokens_ids_and_clocks`).


Part 0025d (layered config, models, providers, skills, tools, MCP routes) requirements live in
`specs/0025d-settings-providers.md` (continuation of this file).

## Tests

- `crates/daemon/src/{auth,admission,error,shutdown}.rs` unit tests (7): constant-time compare,
  64-hex unique tokens, grant order/parse, request-id validation, token-bucket refill/burst,
  pinned error code table, shutdown latch/wakeup.
- `crates/daemon/src/contract/client.rs` unit test (1): typed client frames parse with the
  `type` tag consumed by the dispatcher; unknown, missing and mistyped keys are named by
  pointer.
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
- `apps/cli/tests/daemon_cli.rs` (3): hidden `daemon` / visible `web` help surface, empty-host
  startup error path, `daemon schema` writes then `--check` passes and names a stale file.
- `crates/daemon/tests/sessions.rs` (2): session CRUD/patch/fork/undo/export/import/delete,
  archive/restore in v1+v2 with include_archived filtering.
- `crates/daemon/tests/messages.rs` (2): transcript/events pagination + filters, async
  prompt/steer/cancel/queue/idempotency and grant checks.
- `crates/daemon/tests/leases.rs` (1): writer lease acquire/conflict/release and single writer.
- `crates/daemon/tests/ws.rs` (4): ticket single-use/direct auth, HTTP→WS lifecycle with
  reconnect by seq and unsubscribe, two-client observation/writer lease, frame errors and
  read-grant restrictions.
- `crates/daemon/tests/broker.rs` (5): approval round trip/first-wins/no-client deny,
  timeout fallback, question round trip/dismissal/no-client, cancel_session, answer parsing.
- `crates/daemon/tests/approvals.rs` (3): WS approval round trip + HTTP deny + conflict,
  no-interactive fallback, question round trip + recorded note + HTTP dismissal.
- `crates/daemon/tests/feed.rs` (8): encode-once sharing, no encode without subscribers,
  slow-subscriber-only eviction, catch-up watermark, full-queue release, ephemeral kind filter,
  internal kinds, cleanup and non-blocking publication.
- `crates/daemon/tests/contract.rs` (7): generated files current, OpenAPI routes/error table,
  AsyncAPI + TypeScript coverage, key table vs struct schemas, client frame parsing/paths,
  server frame shapes, unknown-key rejection over a live socket.
- `crates/daemon/tests/models.rs` (2): every live response (sessions, then settings/providers/
  skills/tools/MCP) deserializes into its typed model.
- `crates/config/src/layered.rs` unit tests (5): managed sections replace wholesale and are
  reported, no-managed passthrough, managed policy precedence, managed path resolution, atomic
  0600 writes.
- `crates/mcp/src/config_file.rs` unit tests (2): missing file empty + round trip 0600,
  malformed document names the path.
- `crates/daemon/src/service/{settings,providers_view,providers_edit,mcp}.rs` unit tests (9):
  redaction, patch merge/managed/unknown sections, unset/invalid values, catalog aliases,
  wire/auth validation, provider add/update/remove without key leakage, bad bodies, MCP entry
  round trip, invalid entries and OAuth on stdio.
- `crates/daemon/tests/settings.rs` (2), `settings_managed.rs` (1), `catalog.rs` (2),
  `mcp_routes.rs` (1): config get/redact/patch/grants, provider CRUD/catalog/check/grants,
  managed tier lock + effective values + policy denial, skills catalog/detail/activation,
  tools catalog, MCP CRUD/test/auth status.
- `crates/daemon/tests/cassette.rs` (4): cassette replay, drift reporting, redaction and live
  slow-subscriber eviction.
- `crates/sdk` tests (238): unchanged suite covers session-approval fingerprints, permission
  modes and existing session lifecycle with the new archive marker/cwd helpers.

## Out of scope

- Terminal routes over the PTY service (0054a–b) and terminal binary WS frames. SSE
  transport for the feed (WebSocket only for now).
- TLS termination, remote (non-loopback) exposure policy and mDNS discovery; the server speaks
  plaintext HTTP and is loopback-only by default.
- Durable session storage for browser sessions (sessions are per-daemon in memory); explicit
  multi-lease scoring beyond one exclusive writer lease per session.
