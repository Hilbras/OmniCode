---
title: Verification
description: How the whole OmniCode project is checked and tested end to end.
---

# Verification

OmniCode verifies the full stack in layers: static repository consistency,
unit and crate integration tests, protocol-contract drift, a route/auth matrix
against the live router, real daemon turns with a mock provider, a real CLI
daemon process, a real browser against the built SPA served by the daemon, and
static security/documentation gates.

## Quick commands

```bash
# Static repository wiring (workspace members, crate tables, docs links and
# sidebar slugs, package scripts, generated contract copies, CI gates)
npm run check:project
node scripts/check-project.mjs --self-test

# Fast verification: static checks + web typecheck/lint/tests/build/budget +
# docs site build + mock-daemon Playwright e2e
npm run verify

# Full verification: fast stages + SDK/daemon schema drift + rustfmt + clippy
# -D warnings + workspace tests + live daemon/SPA Playwright e2e
npm run verify:full

# Individual gates
npm run web:test
npm run web:typecheck
npm run web:lint
npm run web:build
npm run web:budget
npm run web:e2e
npm run web:e2e:live
npm run site:build
```

`npm run verify:full` needs a built `omnicode` binary and Chromium-family
browser. Locally:

```bash
cargo build -p omnicode
npm run web:build
OMNICODE_BIN=$PWD/target/debug/omnicode \
PLAYWRIGHT_CHROMIUM_PATH=/usr/bin/brave-browser \
npm run web:e2e:live
```

If `CARGO_TARGET_DIR` is set, the live harness resolves `$CARGO_TARGET_DIR/debug/omnicode`
(or pass `OMNICODE_BIN=<absolute path>`). On CI, Playwright installs its own
Chromium with `npx playwright install --with-deps chromium`. The default
`npm run web:e2e` ignores the live spec and uses only the scripted Node mock
daemon.

## What each layer proves

| Layer | Where | Proves |
| --- | --- | --- |
| Static project check | `scripts/check-project.mjs` | Cargo workspace members exist and match AGENTS/README; every crate/app is documented; npm scripts referenced by docs exist; docs sidebar slugs and relative Markdown links resolve; `specs/daemon/client.ts` and `client-http.ts` are byte-identical to the copies in `apps/web/src/api`; CI contains the verification gates |
| Guards | `scripts/guard-*.mjs`, `scripts/prompt_surface.mjs` | ≤400-line files, no legacy naming, crate layering direction, prompt-surface snapshots |
| Rust crate/integration suites | `crates/*/tests`, `apps/cli/tests` | Each subsystem's behavior, error contracts and edge cases (agent loop, kernel/wire log, providers, MCP, hooks, plugins, history, PTY, daemon HTTP/WS, SDK, TUI, CLI) |
| Route/auth/method matrix | `crates/daemon/tests/route_matrix.rs` | Every OpenAPI operation is mounted on the live axum router; non-public operations reject missing auth with `401`; read-grant sessions are allowed on read routes and refused with `403 forbidden_grant` on interactive/admin routes; unknown paths are `404` and wrong methods are `405` |
| Real provider turn | `crates/daemon/tests/full_turn.rs` | Config → daemon → SDK/agent loop → mock SSE provider → kernel wire log → live WS stream → `/messages`, `/events`, `/export`, `/runtime`; late-subscriber replay and multi-turn history sent back to the provider |
| Real approval + history | `crates/daemon/tests/tool_flow.rs` | Manual-mode Read + Write tool calls; approval request over WS; HTTP allow writes the file; history turn/diff and restore; denied approval creates no file and returns the denial to the provider |
| CLI daemon process | `apps/cli/tests/daemon_live.rs` | The `omnicode web --no-open` process serves a built SPA with CSP/cache headers and `web_ui` capability, exchanges a token for an HttpOnly cookie, runs a real provider turn, and exits cleanly on `/api/v1/shutdown` |
| Live browser e2e | `apps/web/e2e/live.spec.ts` | Built SPA served by the real daemon: `#token=` cookie bootstrap, CSP, real WS + provider reply in the transcript, reload replay from durable events, real approval dialog + Write + Files panel |
| Mock browser e2e | `apps/web/e2e/chat.spec.ts`, `parity.spec.ts` | Deterministic UI flows: streaming/reconnect cursor, theme/locale persistence, files policy refusal, dock shortcut/close |
| Web unit/component tests | `apps/web/tests` | Event projector, stores, markdown sanitizer/XSS corpus, diff, keymap, terminal frame codec, approvals/questions/plan review, files UI, i18n parity, generated-contract pin, API path ↔ OpenAPI coverage |
| Contract drift | `omnicode daemon schema --check`, `omnicode sdk schema --check` | Generated OpenAPI/AsyncAPI/TypeScript and SDK schema files match Rust sources |
| Docs site | `npm run site:build` | All docs pages, sidebar links and internal references render through Astro/Starlight |

## CI jobs

| Job | Runs |
| --- | --- |
| `Rust (fmt, clippy, tests, guards)` | `cargo fmt --all --check`, clippy `-D warnings`, `cargo test --workspace`, `check-project`, three guards, prompt-surface, SDK + daemon schema drift |
| `Web UI (tests, typecheck, lint, build, e2e)` | Vitest, vue-tsc, Biome, production build, bundle budget, Playwright mock-daemon e2e |
| `Live daemon + SPA e2e` | `cargo build -p omnicode`, `npm run web:build`, Chromium install, `npm run web:e2e:live` |
| `Docs site` | `npm run site:build` |

## Current verified totals

As of 2027-01-02: **1605 tests** — 1540 Rust tests across 375 test binaries plus
65 Vitest tests across 15 files — and **6 Playwright specs** (4 scripted
mock-daemon + 2 live daemon/SPA). The full Rust workspace suite, `cargo fmt
--check`, clippy `-D warnings`, schema drift, project/guards checks, `npm run
verify`, `npm run web:e2e:live` and the docs-site build (38 pages) are green.

## Known limits

- `cargo deny` / `cargo audit` are not installed in this environment; the
  dependency advisories tracked in project notes remain open and are not
  silently waived. Add them to CI where the tools are available.
- The mock provider is an OpenAI-compatible SSE loopback server. Real
  third-party network providers are exercised by provider wire tests and
  optional live configuration, not by the hermetic verification suite.
- The embedded browser engine, remote control tunnel, desktop chrome and
  native updater are gated (Wave 4/5); verification covers their honest
  capability flags/notices, not unavailable backends.
- `npm run verify` fast mode requires a Chromium-family browser (or
  `PLAYWRIGHT_CHROMIUM_PATH`); `verify:full` additionally requires a built
  `omnicode` binary and may be run inside the same memory/CPU caps used for
  local test runs.
