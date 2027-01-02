# OmniCode governance — standing rules

Small files (≤ ~400 lines), one responsibility each.
Plans, timing, memory live in `.tmp/` (gitignored) — see `.tmp/PROJECT-MEMORY.md`.

## Workspace

| Crate | Role |
|---|---|
| `crates/protocol` | Wire contract (event records, ids, versions) + JSON Schema |
| `crates/kernel` | Wire log (BLAKE3 chain), blob CAS, SQLite projection, replay |
| `crates/session` | Session lifecycle: create/open/fork/undo/export/import, events, durable inbox, execution claims, log |
| `crates/config` | Layered TOML config (global → project → managed policy), including `[compaction]` and `[auxiliary.<task>]` |
| `crates/prompt` | Layered system prompt, AGENTS.md / SYSTEM.md / SOUL.md, reminders, prompt context |
| `crates/tools` | Tool contract, registry, scheduler, truncation/spill, builtin tools |
| `crates/skills` | SKILL.md parser, roots, discovery, trust, catalog, activation, scan, lock |
| `crates/mcp` | MCP client, config, policy, naming, grants, transports (stdio, Streamable HTTP, SSE), pool, in-process server |
| `crates/egress` | Policy-checked HTTP/SSE client over rustls, egress broker, DNS pinning, credential injection |
| `crates/auth` | Managed account: OAuth 2.0 device flow, regions, 0600 token store, login/logout |
| `crates/providers` | Provider wire adapters (OpenAI Chat/Responses, Anthropic, Google GenAI, Vertex AI) and presets |
| `crates/sandbox` | Linux (bwrap/Landlock/seccomp/cgroups), macOS Seatbelt and Windows AppContainer sandbox plans |
| `crates/shell-policy` | tree-sitter-bash parsing, dangerous-command guard, exec policy rules |
| `crates/agent` | Turn state machine (prompt → model → tool calls → settle), policy algebra and statements |
| `crates/subagent` | Subagent profiles, agent `.md` files, scoped discovery, templates, secondary-model pool |
| `crates/tasks` | Background task records/store, process supervision, task registry and events |
| `crates/cron` | Cron schedules/jitter/coalescing, durable jobs + executions ledger, automation entities/actions/leader lease |
| `crates/memory` | Memory model/scope isolation/trust algebra/durable store, lexical retrieval, capture/consolidation/continuity, prompt injection + curated frozen snapshot; tools/config `[memory]`/`/memory` in consumers |
| `crates/hooks` | External hook rules (`[[hooks]]`), matcher/dedupe, process runner (stdin JSON, process group, timeout, fail-open), decisions and `hook_decision` events |
| `crates/plugins` | Declarative plugin manifests (validation, permissions, semver engines), install sources, contributions (skills/agents/MCP/hooks/commands/instructions) |
| `crates/history` | Content-addressed file snapshots, bounded diffs, restore, retention, git checkpoints, transcript FTS search |
| `crates/media` | Image decode/resize/region crop/budget compression and video frame limits |
| `crates/lsp` | stdio LSP client pool, server defaults/`.omnicode/lsp.toml`, code-intelligence formatting |
| `crates/pty` | Persistent PTY service core: per-terminal actor/reader/writer/waiter threads, byte-bounded queues, VT state, replay tail, owned snapshots, controller/observer roles, attach tickets |
| `crates/daemon` | Local daemon: axum HTTP + WS API (sessions, settings, surfaces, terminals, parity routes, managed account), SPA hosting/CSP, auth grants, admission, typed generated OpenAPI/AsyncAPI/TypeScript contracts |
| `crates/sdk` | Harness/Session facade, event cursor, approvals, channels, compaction, auxiliary model routes/observer hooks, schema generation |
| `crates/tui` | Interactive terminal UI (ratatui): trust gate, welcome, editor, footer, slash commands + pages (`/settings`, `/experiments`, `/editor`, `/connectors`, `/restore`, `/model`, `/providers`, `/mcp`, `/skills`, `/tasks`, `/plugins`, `/memory`, `/help`, …), built-in/dynamic skill activation, Updates panel, full keybindings (newline, Ctrl-G editor, input undo, Esc Esc undo selector, Ctrl-P/N), `tui.toml` prefs, custom themes (`themes/custom.toml`), PTY capture tests |
| `apps/cli` | Thin `omnicode` binary — no args opens the TUI or `-p` prompt mode (stream-json input/output, `--json-schema`, headless `/goal` exit codes, `--skills-dir`/`--add-dir`); subcommands: session, tools, skills, mcp, provider, auth, sdk, prompt, web, hidden daemon, fork/export/import/apply, login/logout (future-wave stubs report unavailable) |
| `apps/web` | Vue 3.5 + Pinia browser renderer over the generated daemon contract: resizable shell/sidebar, virtualized rich chat, tool cards, composer 2.0, tabbed panel + terminal docks, settings/auth/onboarding, en/zh i18n, keymap, studio/oc-2 themes |
| `apps/site` | Astro 7 + Starlight documentation site consuming `docs/` |

Layer order: `prompt < protocol < kernel < session < auth < sdk < tui`; `tools → skills`,
`daemon`/`pty`/`cron`/`mcp`/`memory` standalone (direction enforced by `scripts/guard-layering.mjs`).

Planned app: `apps/desktop` (native Rust GPU app — no Electron; W4-01).

## Commands

```
cargo check --workspace --all-targets
cargo nextest run --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
cargo audit
node scripts/check-project.mjs
node scripts/guard-file-size.mjs
node scripts/guard-legacy-naming.mjs
node scripts/guard-layering.mjs
node scripts/prompt_surface.mjs --check
omnicode sdk schema --out specs/sdk --check
omnicode daemon schema --out specs/daemon --check
npm run web:test
npm run web:typecheck
npm run web:lint
npm run web:build
npm run web:budget
npm run web:e2e
npm run web:e2e:live
npm run verify
npm run verify:full
npm run site:build
```

## Rules

1. ≤ ~400 lines per file; split before growth.
2. No legacy Kimi/Moonshot naming; no ported old code.
3. Protocol types are the single source of truth; generate TS/OpenAPI from Rust.
4. All durable state goes through the kernel (`wire.jsonl` truth, SQLite index rebuildable).
5. No panics on IO/corruption paths — typed errors (`thiserror`).
6. Security-sensitive constants (hard-deny, approval floors) live in one place and are test-pinned.
7. Every edit updates the affected docs (README / `docs/`) and is committed and pushed to GitHub.
