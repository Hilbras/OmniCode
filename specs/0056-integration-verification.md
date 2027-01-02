# 0056 — Full-project integration verification

Status: **implemented 2027-01-02** (CHK-01..CHK-10). Program: `CHK`.

## Requirements

### 0056-1 — Static project consistency (CHK-02)

- R1. `scripts/check-project.mjs` verifies the repository wiring from the
  filesystem, without building:
  - Cargo workspace members exist on disk; every `crates/*` and `apps/cli`
    appears in the AGENTS.md workspace table and README crate list; every
    non-Rust app (`apps/web`, `apps/site`) is listed in AGENTS.md and README.
  - Root `package.json` scripts referenced by AGENTS.md/README exist; docs-site
    sidebar slugs resolve to `docs/<slug>.md` (or `docs/index.md` for `/`).
  - Relative Markdown links in README.md and `docs/**/*.md` resolve to
    existing files (external URLs, anchors and generated dirs are ignored).
  - Generated web contract copies `apps/web/src/api/{client,models}.ts` are
    byte-identical to `specs/daemon/{client,client-http}.ts`.
  - CI workflow contains the verification gates: project check, guards,
    prompt-surface, web budget, web e2e and live e2e.
  - `--self-test` exercises the checker helpers against synthetic fixtures and
    exits non-zero on failure; root script `npm run check:project`.
- R2. The CI Rust Guards step runs `node scripts/check-project.mjs`.

### 0056-2 — Route, auth and method matrix (CHK-03)

- R3. `crates/daemon/tests/route_matrix.rs` walks
  `omnicode_daemon::openapi_routes::routes()` and exercises the live router
  for every operation (path params replaced by `x`):
  - unauthenticated non-public operations return `401 unauthorized` with the
    error envelope and request id;
  - public operations are mounted (never `401`, `404` or `405`);
  - unknown paths return `404 not_found`; wrong methods return `405
    method_not_allowed`;
  - a read-grant session cookie is allowed on Read operations (never `401`/
    `403`) and refused with `403 forbidden_grant` on Interactive/Admin
    operations.
- R4. This complements `tests/contract.rs` (table ↔ OpenAPI) by proving every
  documented operation is actually wired into the axum router and guarded.

### 0056-3 — Real provider turn through the daemon (CHK-04)

- R5. `crates/daemon/tests/common/provider.rs` is a minimal OpenAI-compatible
  SSE mock provider (std TCP listener) with a scripted response queue and
  captured JSON request bodies; supports text steps and tool-call steps.
- R6. `crates/daemon/tests/full_turn.rs` starts a daemon whose `config.toml`
  points provider `local` (`auth = "none"`, `allow_private_network = true`) at
  the mock, then exercises the real stack: HTTP create session → WS ticket +
  subscribe → `POST /prompt` (`wait: true`) → mock SSE → durable events.
  Asserts streamed `prompt_submitted`/assistant events over WS, provider
  request contents, `/messages` user+assistant entries, `/events`, `/export`,
  `/runtime` idle, late-subscriber WS replay, and a second turn whose provider
  request includes prior user/assistant history.
- R7. No scripted/daemon-internal events: the assistant content originates
  from the mock provider through the SDK/agent loop and kernel wire log.

### 0056-4 — Real tool approval and file history (CHK-05)

- R8. In `tool_flow.rs`, a second test runs with `[permissions] mode =
  "manual"` and a mock provider that first calls `Read` on a pre-existing
  workspace file, then `Write` (with an approval in between) and finally
  returns a text after the tool result. The browser-less client: receives an
  approval request over WS, approves it via `POST /api/v1/approvals/{id}`,
  awaits the real turn, and asserts the file was rewritten,
  `approval_decided`/`tool_call`/`tool_result` events exist, the assistant
  text is durable, and `/history` + `/history/{turn}` report the modified
  file with its pre/post hashes and diff.
- R9. A denied approval (`decision: "deny"`) does not create the target file;
  the provider receives a tool error/result and the turn still settles with
  its final text.
- R10. With `[experimental] file_restore = true`,
  `POST /api/v1/sessions/{id}/history/{turn}/restore` rewrites the pre-turn
  content of the modified file (the restore route is drift-checked against
  the recorded after-image), and `GET .../fs/file` returns the restored
  bytes.

### 0056-5 — CLI process against the real daemon (CHK-06)

- R11. `apps/cli/tests/daemon_live.rs` spawns the real `omnicode` binary
  (`web --no-open --host 127.0.0.1 --port <free>`) with a temp home, mock
  provider config and `OMNICODE_WEB_DIR` pointing to a temp built SPA. It polls
  `/healthz`, reads the token file, and asserts:
  - `/` serves the SPA with CSP/security headers; hashed asset carries
    immutable cache headers; `/api/v1/meta` reports `capabilities.web_ui=true`;
  - token exchange issues a session cookie; cookie-authenticated create +
    prompt (`wait: true`) produces the mock provider's reply in `/messages`;
  - `POST /api/v1/shutdown` makes the child exit successfully.
- R12. The test cleans up the child process on failure and never touches the
  user's real home (all paths under a temp dir; process env overrides removed).

### 0056-6 — Real browser against the real daemon (CHK-07)

- R13. `apps/web/e2e/live-daemon.ts` starts the repo's built `omnicode` binary
  (`OMNICODE_BIN`, else `target/debug/omnicode` from `CARGO_TARGET_DIR`) with a
  Node mock SSE provider, temp config/workspace, `OMNICODE_WEB_DIR=apps/web/dist`
  and a free loopback port; returns bootstrap URL, token/home/work, captured
  provider requests and a cleanup function. Missing binary/dist fails with an
  actionable error.
- R14. `apps/web/e2e/live.spec.ts` runs under `playwright.live.config.ts`
  (`npm run web:e2e:live`); the default `web:e2e` ignores it. Test 1: a session
  created over real HTTP; browser opens the `#token=` bootstrap URL, which is
  exchanged for the cookie and stripped; CSP header present; connection live;
  typing a prompt streams the real provider reply into the transcript; provider
  request captured; reload without fragment replays the durable reply.
- R15. Test 2: `[permissions] mode = "manual"` + Write tool call; the real
  approval dialog appears, clicking Approve once writes the file inside the
  workspace, the final provider reply renders, and the file appears in the
  Files panel. The provider's second request includes the tool result.
- R16. CI adds an integration job that installs Rust + Node, builds
  `omnicode` and `apps/web/dist`, installs Playwright Chromium and runs
  `npm run web:e2e:live`.

### 0056-7 — Cross-surface contract usage (CHK-08)

- R17. `apps/web/tests/contract_usage.test.ts` scans the web API source
  (`src/api/*.ts`) for literal/template `/api/v1|v2` paths (queries and
  interpolations normalized) and asserts each matches an OpenAPI document path;
  fails on a typo or undocumented route. Also asserts the generated web copy
  includes the parity/account/terminal DTOs the client imports.

### 0056-8 — Orchestration, CI and documentation (CHK-09)

- R18. `scripts/check-all.mjs` (`npm run verify` fast, `npm run verify:full`
  full) runs stages sequentially with timings and a summary: static
  (`check:project`, guards, prompt-surface), web (`typecheck`, `lint`, `test`,
  `build`, `budget`), docs (`site:build`), e2e (`web:e2e`); `--full` adds
  schema drift, Rust fmt/clippy/workspace tests, and `web:e2e:live`; supports
  `--skip-rust`, `--skip-e2e`, `--list`; exits non-zero on the first failure.
- R19. New `docs/project/verification.md` (site sidebar entry + README link)
  documents the matrix, commands, what each suite proves, CI jobs and known
  limits (including live e2e prerequisites); `docs/project/contributing.md`,
  `docs/guides/web.md`, AGENTS.md commands and README link the new gates.
- R20. CI Rust job adds `node scripts/check-project.mjs`; web job's existing
  gates stay; integration job runs `web:e2e:live`.

### 0056-9 — Final verification (CHK-10)

- R21. All gates green: full Rust workspace tests (capped scope), fmt, clippy
  `-D warnings`, guards, prompt-surface, SDK/daemon schema drift, web
  typecheck/lint/test/build/budget/e2e/live-e2e, docs-site build, and
  `npm run verify`; new totals recorded in README/roadmap/changelog/verification
  guide; `.tmp` tracker/memory/timing updated; commit pushed and CI green.

## Out of scope

- Re-running unavailable external auditors (`cargo deny`/`cargo audit` remain
  documented known-open advisories in memory/CI policy; not installed here).
- Live third-party network providers, real browser engines (gated W5), or
  producing release installers.
