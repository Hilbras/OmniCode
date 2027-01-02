# 0055 — Daemon web delivery, typed contract and parity routes

Status: **implemented 2027-01-02** (WEB-01, WEB-02, WEB-03). Extends the
0025 daemon and the 0026 web renderer. Behavior only; no legacy code ported.

## Requirements

### 0055-1 — SPA hosting and secure bootstrap (WEB-01)

- R1. `DaemonOptions::with_web_dir` / `OMNICODE_WEB_DIR` configures a built SPA
  directory; `omnicode_daemon::web::discover_web_dir` finds `apps/web/dist`
  from the cwd ancestors, explicit env, or installed `web` directories. The
  CLI passes it when starting `omnicode daemon`/`omnicode web`.
- R2. `GET /` serves `index.html` from the configured assets; unmatched
  extensionless paths fall back to `index.html` for history routing; missing
  asset paths and all unknown `/api/*` paths remain JSON `404 not_found`.
- R3. Static responses set `content-type` by extension, immutable caching for
  hashed assets and `no-store` for the index, `X-Content-Type-Options:
  nosniff`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`, and CSP
  on HTML (`default-src 'self'; script-src 'self'; ... frame-ancestors
  'none'`). Path decoding rejects `%2e%2e`, backslashes, NUL and prefix
  escapes; canonical path must stay inside the asset root.
- R4. Without assets the daemon keeps the legacy fragment-exchange bootstrap
  page (same HTML contract tested by `tests/auth.rs`) and the page now carries
  a strict CSP.
- R5. Same-origin web boot exchanges `#token=` via `POST /api/v1/auth/exchange`
  for the HttpOnly session cookie (`lib/boot.ts`), clears the token, and sends
  no `Authorization` header afterwards; the dev server keeps `#api=` + bearer
  mode. A rejected exchange shows an auth failure banner, not a blank app.
- R6. Tests: `tests/web_assets.rs` covers index/assets/CSP/cache/fallback/
  traversal/API isolation; `tests/auth.rs` keeps the no-token bootstrap
  assertion.

### 0055-2 — Typed contract (WEB-02)

- R7. Remaining web-consumed `Value` responses are typed: memory, tasks, cron,
  history, runtime, plugins, connections, search hits, config sections and
  message entries (`TranscriptEntry`). Domain structs (`MemoryRecord`,
  `TaskRecord`, `TaskStatus`, `CronJobView`, `HistoryStatus`, `TerminalSnapshot`,
  `InstalledPlugin`, `SearchHit`) derive `JsonSchema`.
- R8. `ConfigResponse.sections` is the typed `Config`; redaction still happens
  before conversion and managed sections stay listed.
- R9. `MessagesResponse.entries` uses `TranscriptEntry`; `/runtime` returns
  `RuntimeView`; search returns `Vec<SearchHit>` directly.
- R10. WebSocket frame schemas carry literal `type` tags in generated
  TypeScript (`type: "event"`, `type: "approval_request"`, …); the generated
  `ServerFrame`/`ClientFrame` unions narrow without manual casts.
- R11. `client.ts` emits an `EventPayloadMap` + `KnownEventKind` from the typed
  Rust event payload registry (`event_models.rs`) for prompts, deltas,
  assistant messages, tool call/results, approvals, todos, goals, compaction,
  file changes, retries, guards, skills, notes, memory/hooks/inbox/rename and
  budget events.
- R12. `client-http.ts` exports every DTO used by the web client (config
  sections, providers/models, skills/tools, files, workspaces, uploads,
  search, memory/tasks/cron/history, plugins/connections, GUI state, MCP,
  terminals) so `apps/web` has no hand-written wire interfaces for these
  routes.
- R13. `omnicode daemon schema --out specs/daemon` regenerates all four files;
  `tests/generated.test.ts` pins the copies in `apps/web/src/api/`.

### 0055-3 — Parity routes & capabilities (WEB-03)

- R14. `GET /api/v1/sessions/{id}/queue` lists pending durable inbox items as
  `QueueListResponse`; the existing `POST /queue` admission shares the path.
- R15. `POST /api/v1/sessions/{id}/compact` runs manual compaction on a
  blocking worker and returns the durable `EventResponse`.
- R16. `GET|POST|PATCH /api/v1/sessions/{id}/goal` read/create/pause/resume/
  cancel/block goals; cancellation returns the cleared goal (`null`).
- R17. `POST /api/v1/sessions/{id}/btw` runs a read-only side question on a
  blocking worker and returns `SideAnswer`; empty prompts fail validation
  before any provider call.
- R18. `GET /api/v1/workspaces` derives workspace directories and session
  counts from existing session metadata (no new durable store).
- R19. `/api/v1/account` exposes managed-account status, API-key login,
  logout, userinfo and plan usage; device login starts in the background and
  is polled by id. Responses never include credentials.
- R20. `GET /api/v1/meta` includes `capabilities` (`terminals`, `plugins`,
  `mcp`, `account`, `compact`, `goals`, `btw`, `browser: false`,
  `remote_control: false`, `web_ui`). Clients hide/disable unavailable panels
  from this object.
- R21. Tests: `tests/parity_routes.rs` covers capabilities, workspaces, queue
  admission/listing, goal lifecycle, btw validation, read-grant denial and
  account login/logout redaction; `tests/models.rs` re-validates DTOs.

## Out of scope

Queue item dismissal has no SDK primitive; the web UI lists queued items and
messages flow through inbox events. Background SPA embedding inside the CLI
binary is deferred to packaging (W4); the daemon serves a directory or the
discovered checkout build.
