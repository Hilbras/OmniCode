<p align="center">
  <img src="public/icon.svg" alt="OmniCode" width="112" height="112">
</p>

<h1 align="center">OmniCode</h1>

<p align="center"><strong>The local-first, Rust-native coding agent runtime.</strong><br>
Fast, secure, durable — one binary for terminal, SDK, and future desktop and web surfaces.</p>

<p align="center">
  <a href="https://github.com/Hilbras/OmniCode/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/Hilbras/OmniCode/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://github.com/Hilbras/OmniCode/releases"><img alt="Release" src="https://img.shields.io/github/v/release/Hilbras/OmniCode?include_prereleases&sort=semver"></a>
  <img alt="Rust" src="https://img.shields.io/badge/Rust-1.100.1%20%C2%B7%20edition%202024-orange">
  <img alt="Tests" src="https://img.shields.io/badge/tests-1605%20passing-brightgreen">
  <img alt="License" src="https://img.shields.io/badge/license-MIT-blue">
  <a href="https://github.com/Hilbras/OmniCode"><img alt="GitHub" src="https://img.shields.io/badge/GitHub-Hilbras%2FOmniCode-181717"></a>
  <a href="https://github.com/Hilbras/OmniCode/stargazers"><img alt="Stars" src="https://img.shields.io/github/stars/Hilbras/OmniCode?style=social"></a>
</p>

---

OmniCode is an agentic coding runtime built from the ground up in Rust. Every trusted path — the
event-sourced wire log, the agent loop, tool scheduling, policy, shell parsing, egress, storage and
the terminal UI — is native Rust. Durable state is append-only and hash-chained, derived indexes are
rebuildable, and every security decision is explicit.

> **Status:** active development. Wave 0, Wave 1 (runtime services, 16/16), Wave 2 (platform
> services, 21/21), Wave 3 (daemon, PTY, surfaces, 14/14), the advanced web parity program
> (WEB-01..23, specs 0055 + 0026d–i) and full-project verification (CHK-01..10, spec 0056) are
> complete: **1605 tests passing** (1540 Rust across 375 test binaries + 65 web), plus 6 Playwright
> e2e specs (4 mock-daemon + 2 live daemon/SPA); clippy `-D warnings`, fmt, project-consistency,
> file-size/layering/naming guards, prompt-surface snapshots, SDK/daemon schema drift, full-stack
> live e2e and docs site all green. See [Verification](docs/project/verification.md) and
> [Roadmap](docs/project/roadmap.md).

## Why OmniCode

| | |
|---|---|
| **Rust-native core** | 27 workspace crates: protocol, kernel, session, config, prompt, tools, skills, MCP, providers, egress, auth, sandbox, shell-policy, agent, subagent, tasks, cron, memory, hooks, plugins, history, media, lsp, SDK, TUI, daemon, PTY. No Node runtime in the hot path. |
| **Durable by design** | Every turn is a BLAKE3 hash-chained `wire.jsonl` event log per agent. SQLite/FTS5 projection is rebuildable. Write-ahead execution claims, bounded crash recovery, durable inbox, session log follow, content-addressed file-history snapshots with bounded diffs/restore, searchable transcript FTS with live tail and optional LLM summaries, provider usage anchors and fork/undo/export/import are first-class. |
| **Fail-safe security** | Permission modes (`manual`, `auto`, `yolo`), ordered `[policy]` statements across repo/user/org/managed layers with last-match wildcards, composable policy algebra with case-aware path matching, hard-deny patterns, tree-sitter-bash dangerous-command guard, data-only exec policy, bubblewrap/Landlock/seccomp-bpf/Seatbelt/AppContainer sandbox (deny-read paths, cgroup limits), per-run token-authenticated egress broker with SSRF/redirect checks, host allowlist + credential injection + DNS pinning. |
| **Real terminal UI** | Full-screen ratatui app: trust gate, streaming transcript, inline approvals, slash-command pages (settings/experiments/editor/connectors/restore/skills/tasks/plugins/memory and more), built-in and dynamic skill activation, Updates panel paging, full keybindings (newline, Ctrl-G editor, input undo, Esc Esc undo selector), `tui.toml` preferences and custom themes, task and subagent panels, swarm dashboard, plan mode, goals. |
| **Extensible** | Skills (`SKILL.md`), MCP servers (stdio), subagent profiles, background tasks, cron and automations, external hooks (20 events), declarative plugins, a durable inbox with steer/queue delivery, auxiliary model routes with key-pool rotation/fallback ladders/stream watchdog, a typed memory system with trust algebra, language-server code intelligence (`Lsp`), and per-session/turn/agent usage accounting with `[budgets]` hard limits and optional pricing. |
| **Surfaces** | One local daemon serves the built SPA (cookie bootstrap, CSP/security headers, SPA fallback) and a browser renderer (`apps/web`: workspaces/pins, virtualized rich chat, tool cards, composer 2.0 with slash/mention/attachments/queue/steer, tabbed panel dock, multi-terminal dock, files/editor/diff/history, tasks/cron, memory, skills/plugins/MCP admin, settings incl. providers/account/shortcuts, auth + onboarding, en/zh i18n, keymap, studio/oc-2 themes), alongside the terminal UI and a Rust SDK. |
| **Scriptable** | Rust SDK (`Harness` / `SessionHandle`), JSON-RPC 2.0 over stdio, generated JSON Schema + TypeScript contract, and prompt-surface snapshot gates. |

## Quick start

**Requirements:** Rust `1.100.1` (pinned by `rust-toolchain.toml`), Node `>= 26` only for the web/docs
workspace. Linux is the primary target; the sandbox uses `bwrap`, Landlock, seccomp-bpf, composed `bwrap+landlock`, macOS Seatbelt, or Windows AppContainer/Job plans.

```bash
git clone https://github.com/Hilbras/OmniCode.git
cd OmniCode
cargo build -p omnicode

# Check the environment and store
cargo run -q -p omnicode -- doctor

# Optional: sign in to the managed OmniCode account (or `login --api-key <KEY>`)
cargo run -q -p omnicode -- login

# Open the interactive TUI in the current directory
cargo run -q -p omnicode --

# Or run one headless prompt (`-p`; stream-json, stdin and JSON Schema supported)
cargo run -q -p omnicode -- -p "Explain this repository" --model anthropic/claude-sonnet-4-5
```

The default home is `~/.omnicode` (override with `--home` or `OMNICODE_HOME`). Configure a provider
with `/provider` in the TUI, or add it to `~/.omnicode/config.toml` — see
[Configuration](docs/reference/configuration.md).

## What's inside

```
crates/protocol     wire contract: event records, ids, versions, JSON Schema
crates/kernel       append-only wire log (BLAKE3 chain), blob CAS, SQLite/FTS5 + inbox index, replay
crates/session      session lifecycle: create/open/fork/undo/export/import, durable inbox, claims, log
crates/config       layered TOML config + [policy] statements (global → project → org → managed)
crates/prompt       layered system prompt, AGENTS.md / SYSTEM.md / SOUL.md, reminders
crates/tools        tool contract, registry, scheduler, truncation/spill, builtin tools
crates/skills       SKILL.md parser, roots, discovery, trust, catalog, activation, scan
crates/mcp          MCP client (stdio + Streamable HTTP + in-process), config, policy, naming, grants, pool, OAuth store
crates/egress       policy-checked HTTP/SSE client over rustls (no OpenSSL)
crates/auth         managed account: OAuth 2.0 device flow, regions, 0600 token store, login/logout
crates/providers    5 wire adapters: OpenAI Chat/Responses, Anthropic, Google GenAI, Vertex AI + 18 presets
crates/sandbox      Linux/macOS/Windows sandbox plans (bwrap/Landlock/seccomp/Seatbelt/AppContainer), probes, selection
crates/shell-policy tree-sitter-bash parsing, dangerous-command guard, exec policy rules
crates/agent        turn state machine: prompt → model → tool calls → settle
crates/subagent     agent profiles, agent Markdown files, discovery, model pool, runner
crates/tasks        background task supervision, durable records, notifications, WaitFor
crates/cron         cron schedules, jitter, coalescing, durable jobs, automations
crates/memory       memory model, scope isolation, trust algebra, retrieval, curated snapshot
crates/hooks        external hook rules, matcher, process runner, decisions
crates/plugins      declarative plugin manifests, validation, install sources, contributions
crates/history      content-addressed file snapshots, bounded diffs, restore, retention, git checkpoints
crates/media        image decode/resize/region crop/budget compression and video frame limits
crates/lsp          stdio LSP client pool, server defaults/.omnicode/lsp.toml, code-intelligence formatting
crates/sdk          Harness/Session facade, event cursor, approvals, JSON-RPC, schema generation
crates/daemon       local daemon: axum HTTP + WS API (sessions, settings, surfaces, terminals), auth grants, admission, generated contracts
crates/pty          persistent PTY service core: actor/reader/writer threads, bounded queues, VT state, replay, snapshots
crates/tui          interactive terminal UI (ratatui): trust gate, transcript, pages, panels
apps/cli            `omnicode` binary — TUI by default; `-p` prompt mode (stream-json, json-schema, goals); session, tools, skills, mcp, provider, auth, sdk, prompt, web/daemon, fork/export/import/apply
apps/web            Vue 3 web renderer: generated daemon client, WS multiplexer, rich chat/tool cards/composer, panel+terminal docks, settings/auth/onboarding, en/zh i18n, keymap, Playwright e2e
apps/site           Astro 7 + Starlight docs/marketing site (consumes docs/)
scripts/            guards (file size, legacy naming, layering) + prompt-surface gate
specs/              testable requirements + generated SDK and prompt-surface contracts
docs/               documentation source (rendered by apps/site)
```

## Explore the documentation

- [Getting started](docs/guides/getting-started.md) — install, configure a provider, first session
- [Quick start](docs/guides/quick-start.md) — the shortest path from clone to working chat
- [Terminal UI](docs/guides/tui.md) — keys, panels, slash commands, approvals
- [Web UI](docs/guides/web.md) — browser renderer: serving/boot, rich chat, composer, panels, terminals, settings, capability matrix
- [Tools](docs/guides/tools.md) — all builtin tools and how to extend them
- [Subagents & swarm](docs/guides/subagents.md) — delegation, profiles, background work
- [Tasks & cron](docs/guides/tasks-and-cron.md) — supervised processes, schedules, automations
- [Memory](docs/guides/memory.md) — scopes, trust, retrieval, curated snapshot
- [Hooks](docs/guides/hooks.md) — 20 external events, stdin JSON, decisions
- [Plugins](docs/guides/plugins.md) — declarative manifests, contributions, slash commands
- [SDK](docs/guides/sdk.md) — embed OmniCode in Rust or drive it over JSON-RPC
- [Architecture](docs/architecture/overview.md) — crate map, data flow, durability model
- [Security model](docs/architecture/security.md) — permissions, sandbox, egress, secrets
- [Configuration](docs/reference/configuration.md) — every config section
- [Local daemon](docs/reference/daemon.md) — `[daemon]`, auth grants, admission, HTTP + WebSocket API, generated contracts
- [Verification](docs/project/verification.md) — full-project checks, integration layers, live e2e and CI matrix
- [Roadmap](docs/project/roadmap.md) — what is shipped and what comes next

## Development

```bash
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
node scripts/check-project.mjs
node scripts/guard-file-size.mjs
node scripts/guard-legacy-naming.mjs
node scripts/guard-layering.mjs
node scripts/prompt_surface.mjs --check
cargo run -q -p omnicode -- sdk schema --check
cargo run -q -p omnicode -- daemon schema --check

# Web UI
npm run web:test
npm run web:typecheck
npm run web:lint
npm run web:build
npm run web:budget
npm run web:e2e
npm run web:e2e:live    # requires built omnicode + apps/web/dist

# One-shot verification (see docs/project/verification.md)
npm run verify          # static + web + docs + mock e2e
npm run verify:full     # adds schema drift, fmt, clippy, cargo test, live e2e

# Docs site
npm install
npm run site:dev
npm run site:build
```

Rules: small files (≤ ~400 lines, one responsibility), protocol types as the single source of truth,
durable state through the kernel, typed errors (no panics on IO/corruption), security constants in
one place and test-pinned, and **every edit updates the affected docs and is pushed to GitHub**. See
[Contributing](docs/project/contributing.md).

## License

[MIT](LICENSE) © 2026 Hilbras
