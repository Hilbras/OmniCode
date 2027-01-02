---
title: Daemon reference
description: Local daemon transports, authentication, admission limits and HTTP API skeleton.
---

# Local daemon

`omnicode web` starts the local daemon (or attaches to the running instance for the same home)
and opens the browser; hidden `omnicode daemon` runs it in the foreground. See the
[CLI reference](cli.md) for flags and the [security model](../architecture/security.md#local-daemon)
for the auth/admission rationale.

## `[daemon]`

| Field | Default | Meaning |
| --- | --- | --- |
| `host` | `127.0.0.1` | Loopback HTTP bind host |
| `port` | `0` | HTTP bind port (`0` = ephemeral) |
| `socket` | `<home>/daemon.sock` | Unix domain socket path (relative resolves under `home`) |
| `allowed_hosts` | `[]` | Extra exact `Host` header values (with port) accepted by admission |
| `allowed_origins` | `[]` | Extra exact `Origin` values accepted by admission/CORS |
| `max_body_bytes` | `2097152` | Maximum request body size in bytes (must be > 0) |
| `rate_limit_per_second` | `50` | Sustained requests/sec per credential key (`0` disables) |
| `rate_limit_burst` | `100` | Token-bucket burst size (`0` disables) |
| `debug` | `false` | Enable the admin-only `/api/v1/debug/*` routes (also `OMNICODE_DAEMON_DEBUG=1`) |

Loopback names with the bound port (`127.0.0.1`, `localhost`, `[::1]`) and their `http://` origins
are always allowed. The daemon speaks plaintext HTTP and binds loopback by default. Configuration
layers merge non-default `[daemon]` fields; managed policy replaces the section wholesale.

## Files

| Path | Mode | Purpose |
| --- | --- | --- |
| `<home>/daemon.sock` | `0600` | Unix domain socket (default; overridden by `socket`) |
| `<home>/daemon.token` | `0600` | Per-start 64-hex bearer/bootstrap token |
| `<home>/daemon.pid` | `0600` | Running instance JSON `{pid, http, socket?, started_at_ms}` |
| `<home>/daemon.lock` | `0600` | Single-instance `flock` lock |
| `<home>/uploads/<session>/` | `0600` | Session upload store (`upload.json` + content-id files) |
| `<home>/gui/state.json` | `0600` | Persisted GUI client state (≤ 128 keys, 256 KiB) |

Clean shutdown removes the socket, pid and per-start token files and releases the lock.

## Auth and grants

Root secrets are the per-start token and optional `OMNICODE_PASSWORD`; both grant `admin`.
`POST /api/v1/auth/exchange` `{token, grant?}` exchanges a root secret for an in-memory session
cookie (`read` or `interactive`, default `interactive`; `admin` is rejected). The cookie is
`omnicode_session=<id>; Path=/; HttpOnly; SameSite=Strict; Max-Age=86400`. Grants are ordered
`read < interactive < admin`; insufficient grant returns `403 forbidden_grant`.

Clients may send `x-omnicode-client-id`, `x-omnicode-client-name`, `x-omnicode-client-version`
and `x-omnicode-client-ui-mode` (`cli|web|desktop|mobile`).

## Admission and envelope

`Host` and `Origin` are exact allowlists (lowercased Host); violations return `403
host_not_allowed` / `origin_not_allowed`. Allowed origins get exact CORS/preflight (`204`,
max-age 600). Request bodies over `max_body_bytes` return `413 body_too_large`; exhausted
per-credential token buckets return `429 rate_limited` with `Retry-After`. `x-request-id` is
echoed when valid (`[A-Za-z0-9._:-]{1,128}`) or generated as 16 hex chars.

Success is `{ok: true, data, request_id}`; errors are
`{ok: false, error: {code, message, details?}, request_id}`.

| Code | HTTP | When |
| --- | --- | --- |
| `unauthorized` | 401 | Missing/invalid credentials |
| `forbidden_grant` | 403 | Credential grant too low |
| `host_not_allowed` | 403 | Exact Host allowlist mismatch |
| `origin_not_allowed` | 403 | Exact Origin allowlist mismatch |
| `rate_limited` | 429 | Token bucket exhausted (with `Retry-After`) |
| `body_too_large` | 413 | Declared or streaming body over limit |
| `invalid_request` | 400 | Bad grant, identity header or content type |
| `invalid_json` | 400 | Malformed JSON body |
| `not_found` | 404 | Unknown route/session/pending request |
| `method_not_allowed` | 405 | Unsupported method |
| `conflict` | 409 | Already resolved, session exists, or lease held by another client |
| `session_busy` | 409 | Writer lease or active prompt belongs to another writer |
| `managed_policy` | 403 | The config section is locked by the managed document |
| `forbidden_path` | 403 | Path outside the workspace, hard-denied or sensitive (`details.verdict`) |
| `debug_disabled` | 403 | `/api/v1/debug/*` called without `[daemon].debug` or `OMNICODE_DAEMON_DEBUG=1` |
| `internal` | 500 | Internal failure |

**Filesystem policy.** The FS routes resolve every path through the same `PathPolicy` the agent's
tools use (workspace + `[workspace] additional_dirs` + `/add-dir`, `[permissions].hard_deny`
glob patterns, sensitive-file patterns for env/credential/SSH files). Only `Inside` is allowed;
anything else answers `403 forbidden_path` with `details.verdict` (`outside`, `hard_denied`,
`sensitive`). Symlinks are resolved before the containment check, so a workspace symlink that
points outside is refused. Uploads live under `<home>/uploads/<session>/` (0600) with a content
id, so re-sending identical bytes is idempotent.

## Routes

| Route | Grant | Notes |
| --- | --- | --- |
| `GET /` | public | Serves built SPA (`apps/web/dist`, discovered or `OMNICODE_WEB_DIR`) with CSP/cache/security headers and SPA history fallback; otherwise the bootstrap page that exchanges the `#token=` fragment without embedding the token |
| `GET /healthz`, `GET /api/v1/health` | public | `{status: "ok", service: "omnicode-daemon"}` |
| `GET /api/v1/version` | read | `{package, protocol, wire}` |
| `GET /api/v1/meta` | read | Version, API flags, home, identity, grant, credential, `started_at_ms`, `capabilities` (`terminals`, `plugins`, `mcp`, `account`, `compact`, `goals`, `btw`, `browser`, `remote_control`, `web_ui`) |
| `GET /api/v2/meta` | read | v2 routing skeleton |
| `POST /api/v1/auth/exchange` | public | Root secret → session cookie |
| `GET /api/v1/auth/session` | read | Current identity, grant, credential |
| `POST /api/v1/auth/logout` | interactive | Revoke session and clear cookie |
| `POST /api/v1/shutdown` | admin | `202 {shutting_down: true}`, graceful stop |
| `GET /api/v1/sessions` | read | List session views (`include_archived`, `limit`); archived hidden by default |
| `POST /api/v1/sessions` | interactive | Create `{title?, work_dir?}` → `201 {session}` |
| `GET /api/v1/sessions/{id}` | read | Session view (meta, `archived`, `last_seq`, modes, profile, lease) |
| `PATCH /api/v1/sessions/{id}` | interactive | `title`, `profile`, `agent_file`, `model`, `permission_mode`, `plan_mode` |
| `DELETE /api/v1/sessions/{id}` | interactive | Remove session and its directory |
| `POST /api/v1/sessions/{id}/archive` / `restore` | interactive | Durable `note {archived}` marker; hide/show in lists |
| `POST /api/v1/sessions/{id}/fork` | interactive | `{at_seq?}` → forked session view |
| `POST /api/v1/sessions/{id}/undo` | interactive | Append undo marker → `{seq}` |
| `GET /api/v1/sessions/{id}/export` | read | `{document}`; `?include_history=true` adds file history |
| `POST /api/v1/sessions/import` | interactive | `{document}` → `{session}` |
| `POST/DELETE /api/v1/sessions/{id}/lease` | interactive | Acquire/release exclusive 30 s writer lease |
| `POST /api/v1/sessions/{id}/prompt` | interactive | `{text, wait?}` → `202 {accepted}` or `200 {turn}` |
| `POST /api/v1/sessions/{id}/steer` | interactive | `{text}` at next step boundary (409 when no active turn) |
| `POST /api/v1/sessions/{id}/cancel` | interactive | Cancel active turn (`note {cancel_requested}`) |
| `POST /api/v1/sessions/{id}/queue` | interactive | `{text, item_id?}` → durable inbox admission |
| `GET /api/v1/sessions/{id}/queue` | read | Pending durable inbox items (`{items}`) |
| `POST /api/v1/sessions/{id}/compact` | interactive | Manual compaction `{instruction?}` (blocking worker) |
| `GET /api/v1/sessions/{id}/goal` | read | Current goal state or `null` |
| `POST /api/v1/sessions/{id}/goal` | interactive | Create/replace goal `{objective, max_turns?, max_budget?}` |
| `PATCH /api/v1/sessions/{id}/goal` | interactive | Goal action (`pause`/`resume`/`cancel`/`block`) |
| `POST /api/v1/sessions/{id}/btw` | interactive | Side question `{question, context?}` → `{answer, tool_calls}` |
| `GET /api/v1/sessions/{id}/messages` (`/transcript`) | read | Paged transcript (`after_seq`, `limit`) |
| `GET /api/v1/sessions/{id}/events` | read | Raw events (`after`, `limit`, `kinds`) |
| `GET /api/v1/approvals`, `GET /api/v1/questions` | read | Pending approval/question views |
| `POST /api/v1/approvals/{id}` | interactive | `{decision: allow\|allow_session\|deny, reason?}` (first wins) |
| `POST /api/v1/questions/{id}` | interactive | `{answers?: {q: a}, dismissed?: true}` (first wins) |
| `POST /api/v1/ws/ticket` | read | Single-use 30 s WebSocket ticket → `{ticket, expires_in_ms}` |
| `GET /ws` | ticket/bearer/cookie | WebSocket upgrade (see below) |
| `GET /api/v1/config` | read | Effective layered config as sections (secrets `[redacted]`), `managed` locked sections, `user_path`, `managed_path` |
| `PUT /api/v1/config` | admin | `{set?: {section: {…}}, unset?: ["dotted.path"]}` over the user document; merges tables, validates as a whole `Config`, `403 managed_policy` on locked sections |
| `GET /api/v1/providers` | read | Presets and configured entries (`base_url`, `wire`, `auth`, `models`, `has_key`, `denied`, …) |
| `POST /api/v1/providers` | admin | `{id?, base_url, wire?, auth?, header?, api_key?, api_key_env?, models?, allow_private_network?}`; `api_key` → credential store; `409 conflict` |
| `PATCH /api/v1/providers/{id}` | admin | Partial update (presets materialize defaults); empty `api_key` removes the stored credential |
| `DELETE /api/v1/providers/{id}` | admin | Remove entry and credential |
| `GET /api/v1/providers/{id}/models` | read | Known models (offline) |
| `POST /api/v1/providers/{id}/models` | admin | Live `/models` discovery (25 s), not saved |
| `POST /api/v1/providers/{id}/check` | read | `{ok, model, effort, has_key, error?}` resolved like a turn would |
| `GET /api/v1/models` | read | Offline catalog: `default` alias + presets/entries |
| `POST /api/v1/models/refresh` | admin | Discover and persist models per configured provider → `{refreshed, failed}` |
| `GET /api/v1/skills?cwd=` | read | Policy-filtered skill catalog (default cwd: home) |
| `GET /api/v1/skills/{name}?cwd=` | read | `{skill, body}` |
| `POST /api/v1/skills/{name}/activate` | interactive | `{cwd?, args?}` → `{activation, text}` (user-slash trigger, nothing persisted) |
| `GET /api/v1/tools` | read | Builtin tool catalog with parameter schemas |
| `GET /api/v1/search` | read | Kernel index search (`text`, `session_id`, `agent_id`, `project`, `kind`, `since_ms`, `until_ms`, `offset`, `limit` ≤ 100); a session-scoped search also merges that session's live tail |
| `GET /api/v1/sessions/{id}/workspaces` | read | `{work_dir, additional_dirs, local_dirs}` |
| `POST /api/v1/sessions/{id}/workspaces` | interactive | `{path}` = `/add-dir`: canonicalized, must be a directory, written to `.omnicode/local.toml` |
| `DELETE /api/v1/sessions/{id}/workspaces?path=` | interactive | Remove one project-local entry |
| `GET /api/v1/sessions/{id}/fs?path=` | read | List a workspace directory (dirs first, ≤ 2000 entries, `truncated`, `sensitive` flags) |
| `GET /api/v1/sessions/{id}/fs/file?path=` | read | Read a UTF-8 file (≤ 2 MiB; binary refused) |
| `PUT /api/v1/sessions/{id}/fs/file` | interactive | `{path, content, overwrite?}`; atomic temp+rename; `409` unless `overwrite` |
| `POST /api/v1/sessions/{id}/uploads` | interactive | `{name, data_base64}`; basename only; decoded ≤ `min(8 MiB, 3/4·(max_body_bytes−4 KiB))`; `409` at 200 uploads |
| `GET /api/v1/sessions/{id}/uploads` | read | Stored uploads (`id`, `name`, `bytes`, `path`) |
| `GET /api/v1/sessions/{id}/uploads/{upload}` | read | Raw bytes (`application/octet-stream`, `Content-Disposition`) |
| `GET /api/v1/sessions/{id}/memory?scope=&status=&limit=` | read | `{enabled, records, truncated}` for the session's workspace and session scope |
| `GET /api/v1/sessions/{id}/memory/{memory}` | read | One visible memory (`404` when missing or out of scope) |
| `POST /api/v1/sessions/{id}/memory/{memory}/confirm` | interactive | `unverified` → `trusted` (`confirmed`/`unchanged`/`not_active`) |
| `POST /api/v1/sessions/{id}/memory/{memory}/forget` | interactive | `{reason?}`; invalidates the memory (`forgotten`/`not_active`) |
| `GET /api/v1/sessions/{id}/tasks?active_only=&limit=` | read | Background tasks from the shared task manager |
| `POST /api/v1/sessions/{id}/tasks/{task}/stop` | interactive | `{stopped}` (idempotent) |
| `GET /api/v1/sessions/{id}/cron` | read | `{jobs, next_fire_at}` |
| `POST /api/v1/sessions/{id}/cron` | interactive | `{schedule, prompt, recurring?}`; rejected schedules `400` |
| `DELETE /api/v1/sessions/{id}/cron/{job}` | interactive | Remove a job (`404` when unknown) |
| `GET /api/v1/sessions/{id}/history?limit=` | read | `{turns, total, status}` |
| `GET /api/v1/sessions/{id}/history/{turn}` | read | The turn's diff |
| `POST /api/v1/sessions/{id}/history/{turn}/restore` | interactive | Restore the turn's files; `400` unless the experimental file-restore flag is on |
| `GET /api/v1/sessions/{id}/runtime` | read | `{session_id, prompt_running, permission_mode, plan_mode, last_seq}` |
| `GET /api/v1/plugins` | read | `{plugins, diagnostics, engine_host_version}` |
| `POST /api/v1/plugins` | admin | `{source_dir}` installs a local plugin (validated manifest) |
| `PATCH /api/v1/plugins/{id}` | admin | `{enabled}` toggles an installed plugin |
| `DELETE /api/v1/plugins/{id}` | admin | Uninstall a plugin |
| `GET /api/v1/gui/state` | read | Persisted client UI state `{values}` |
| `PUT /api/v1/gui/state` | interactive | Replace the whole object (≤ 128 keys, 256 KiB) |
| `GET /api/v1/gui/state/{key}` | read | One key (`404` when unset) |
| `PUT /api/v1/gui/state/{key}` | interactive | `{value}`; `null` clears the key |
| `DELETE /api/v1/gui/state/{key}` | interactive | Remove one key |
| `GET /api/v1/connections` | read | `{providers, mcp, account}` status composed from the existing readers |
| `GET /api/v1/workspaces` | read | Workspaces derived from session `work_dir` (`{workspaces: [{work_dir, session_count, archived_count}]}`) |
| `GET /api/v1/account` | read | Managed account status (`region`, `oauth_host`, `base_url`, `has_token`, `has_api_key`) |
| `POST /api/v1/account/logout` | interactive | Clear stored managed token/API key (`{logged_out}`) |
| `POST /api/v1/account/login/api-key` | interactive | Write-only API-key login body → status; never echoes the key |
| `POST /api/v1/account/login/device` | interactive | Start OAuth device flow → `{login_id, status, user_code, verification_uri…}` |
| `GET /api/v1/account/login/{id}` | read | Poll device-login progress (`pending`/`complete`/`failed`) |
| `GET /api/v1/account/userinfo` | read | Managed profile (when signed in) |
| `GET /api/v1/account/usage` | read | Managed usage + booster wallet |
| `GET /api/v1/debug/subsystems` | admin + debug | Paths, counts, feed `encoded`, limits (`403 debug_disabled` unless enabled) |
| `GET /api/v1/debug/paths` | admin + debug | Files the daemon writes |
| `GET /api/v1/debug/interactions` | admin + debug | Pending approvals/questions and connection count |
| `GET /api/v1/debug/models?provider=&model=` | admin + debug | Resolved model metadata |
| `GET /api/v1/debug/sessions/{id}/events?limit=` | admin + debug | Recent raw events + watermark |
| `GET /api/v1/debug/sessions/{id}/transcript?limit=` | admin + debug | Transcript rows |
| `GET /api/v1/terminals` | read | Live terminals (owned snapshots) |
| `POST /api/v1/terminals` | interactive | `{command?, args?, cwd?, env?, rows?, cols?}` → snapshot |
| `GET /api/v1/terminals/{id}` | read | Owned snapshot (text, checkpoint, cursor, titles, replay offsets, status) |
| `DELETE /api/v1/terminals/{id}` | interactive | Close (idempotent) |
| `GET /api/v1/terminals/{id}/rows?start=&count=` | read | Bounded row read |
| `GET /api/v1/terminals/{id}/replay?offset=` | read | Raw replay tail from an absolute byte offset |
| `POST /api/v1/terminals/{id}/input` | interactive | `{text?}` or `{data_base64?}` → `{written}`; full queue `409` |
| `POST /api/v1/terminals/{id}/resize` | interactive | `{rows, cols}` → `{rows, cols, checkpoint}` |
| `POST /api/v1/terminals/{id}/title` | interactive | `{title?}` (null clears; OSC title shows again) |
| `POST /api/v1/terminals/{id}/tickets` | interactive | `{role?}` → `{ticket, expires_in_ms}` single-use 30 s |
| `POST /api/v1/terminals/{id}/attach` | read | `{ticket, client?}` → `{role, snapshot}` (reuse `401`) |
| `POST /api/v1/terminals/{id}/promote` | interactive | `{client}` → controller; previous controller stays as observer |
| `POST /api/v1/terminals/{id}/detach` | read | `{client}` → `{detached}` |
| `GET /api/v2/mcp` | read | Configured MCP servers with transport, enabled, target, auth, OAuth status, `pending` |
| `POST /api/v2/mcp` | admin | `{name, config}` in the `mcpServers` shape; `409 conflict` |
| `PATCH /api/v2/mcp/{name}` | admin | `{enabled?, config?}` |
| `DELETE /api/v2/mcp/{name}` | admin | Remove an entry |
| `POST /api/v2/mcp/{name}/test` | admin | Connect, list tools, ping → always `200 {ok, error?, tools, latency_ms, oauth?}` |
| `GET /api/v2/mcp/{name}/auth` | read | `{configured, oauth, pending}` |
| `POST /api/v2/mcp/{name}/auth` | admin | Start OAuth login → `{authorization_url, expires_in_ms}`; tokens stored in the background; `409 conflict` while pending |
| `DELETE /api/v2/mcp/{name}/auth` | admin | Revoke stored tokens |
| `GET /api/v2/sessions` | read | v2 session list (same filtering) |
| `POST /api/v2/sessions/{id}/archive` / `restore` | interactive | v2 archive/restore aliases |

## WebSocket protocol

Connect to `GET /ws?ticket=<ticket>` (or send `Authorization: Bearer` / the session cookie
directly). Control frames are JSON text frames; terminal data uses binary frames (below):

| Direction | Frame | Meaning |
| --- | --- | --- |
| client → server | `{"type":"ping","id"?:…}` | Liveness; server replies `{"type":"pong","id"?:…}` |
| client → server | `{"type":"subscribe","session_id","after":N,"kinds"?:[…]}` | Replay `seq > after`, marker `log_sync` at the watermark, then live events |
| client → server | `{"type":"unsubscribe","session_id"}` | Stop live delivery for that session |
| client → server | `{"type":"approval_decision","id","decision","reason"?}` | Resolve a pending approval (interactive grant) |
| client → server | `{"type":"question_answer","id","answers"?:{…},"dismissed"?:true}` | Resolve a pending question (interactive grant) |
| client → server | `{"type":"terminal_attach","terminal_id","ticket","offset"?}` | Attach to a terminal (single-use ticket); reply `terminal_attached {terminal_id, role, snapshot}` then binary frames |
| client → server | `{"type":"terminal_detach","terminal_id"}` | Detach; reply `terminal_detached {terminal_id}` |
| server → client | `{"type":"terminal_attached","terminal_id","role","snapshot"}` | Attach reply (`controller` or `observer`) |
| server → client | `{"type":"terminal_detached","terminal_id"}` | Detach reply |
| server → client | `{"type":"subscribed","session_id","after","watermark","replay_count","following"}` | Subscription accepted |
| server → client | `{"type":"event","session_id","event":SdkEvent}` | Replayed or live event (`seq` cursor; ephemeral events have `seq: 0`) |
| server → client | `{"type":"approval_request","request":{id,session_id,tool_call_id,tool_name,action,args,requested_at_ms,expires_at_ms}}` | Approval requested by a tool |
| server → client | `{"type":"approval_resolved","id","session_id","decision","reason"?,"decided_by"?,"timed_out"?}` | First decision or fallback |
| server → client | `{"type":"question_request","request":{id,session_id,tool_call_id,questions,requested_at_ms,expires_at_ms}}` | Question asked by a tool |
| server → client | `{"type":"question_resolved","id","session_id","dismissed","answers","decided_by"?}` | First answer or dismissal |
| server → client | `{"type":"error","code","message","path"?}` | Invalid frame, forbidden grant or unknown session (connection stays open); `subscriber_overflow` closes it |

Terminal data uses **binary** frames: `[kind: u8][id_len: u8][terminal id][payload]`.
Server → client: `0x01` output (`seq: u64 BE`, bytes; replayed bytes use `seq 0`), `0x02` EOF,
`0x03` exit (`code: i32 BE`, `i32::MIN` = none), `0x04` resized (`rows: u16 BE`, `cols: u16 BE`).
Client → server: `0x10` input (bytes), `0x11` resize (`rows`, `cols`). Input and resize are
controller-only (`forbidden_grant` otherwise); malformed binary frames answer `invalid_request`
and keep the connection open.

Every frame is a typed contract (`crates/daemon/src/contract/{mod,client,server}.rs`). Client frames are
`extra = forbid`: an unknown key is rejected with `code: "invalid_request"` and `path`, the JSON
pointer of the offending key (`/bogus`, `/answers/Q1`); a missing or mistyped field names its
path too (the type check comes from the frame's property schema). `approval_response` and
`approval_id` are accepted aliases. A `kinds` filter applies to durable events only — ephemeral
events (`seq: 0`) are always delivered.

**Event feed.** Each session publishes once into a server-scoped feed
(`crates/daemon/src/feed.rs`): the event is filtered, JSON-encoded once and the shared immutable
frame is offered, without ever blocking the agent, to every subscribed connection's bounded
queue (4,096 frames). Nothing is encoded while nobody listens; there is no thread per
subscription. `subscribe` registers with the feed before replaying so replay, the `log_sync`
marker and live delivery are gap-free; replay, the marker, pongs, acks and approval/question
broadcasts use a control path and never consume event-queue capacity.

**Slow subscribers.** A connection whose queue fills is evicted on its own: it drains the frames
it already accepted, receives `{"type":"error","code":"subscriber_overflow"}` and is closed,
while other subscribers and the session keep going. Reconnect with `after` = last processed
`seq` to resume.

Approvals/questions are broadcast to interactive connections only and fail closed (deny /
unsupported) when none are connected or on timeout.

## Generated contracts

`omnicode daemon schema [--out <DIR>] [--check]` (hidden) renders the wire contract from the
Rust types into `specs/daemon/` and fails the gate when a committed file is stale:

| File | Content |
| --- | --- |
| `openapi.json` | OpenAPI 3.1 — every REST route with its grant, typed request bodies, query parameters, response models, standard error responses and the error-code table |
| `asyncapi.json` | AsyncAPI 2.6 — both WebSocket frame directions with their `type` discriminators |
| `client.ts` | TypeScript frame interfaces (literal `type` tags), event payload interfaces, `EventPayloadMap` and `ClientFrame` / `ServerFrame` unions |
| `client-http.ts` | Typed TypeScript response models (including transcript entries, config, terminals, parity and account DTOs), `Envelope<T>` and `ErrorEnvelope` |

Generated files are never hand-edited; change the Rust types and regenerate. The schema source
is the workspace `schemars` derive, the two JSON documents are exempt from the 400-line file
guard, and `tests/models.rs` deserializes every live response into its model so the OpenAPI
document cannot drift from the daemon.

Sessions/messages/prompts/WS are 0025b, the feed, contracts and cassette harness are 0025c,
settings/providers/models/skills/tools/MCP are 0025d (`specs/0025-daemon.md`); FS, workspaces,
uploads, search, memory, tasks, cron, history, plugins, GUI state, connections and the gated
debug routes are 0025e (`specs/0025e-surfaces.md`); terminals are 0054b (`specs/0054-pty-service.md`);
SPA hosting, typed DTOs/event payloads and parity routes (queue, compact, goals, btw, workspaces,
account, capabilities) are 0055 (`specs/0055-daemon-web-contract.md`).
