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
| `crates/tools` | Tool contract, registry, scheduler, truncation/spill, builtin tools |
| `crates/skills` | SKILL.md parser, roots, discovery, trust, catalog, activation, scan, lock |
| `crates/mcp` | MCP client, config, policy, naming, grants, transports, pool, in-process server |
| `crates/subagent` | Subagent profiles, agent `.md` files, scoped discovery, templates, secondary-model pool |
| `crates/tasks` | Background task records/store, process supervision, task registry and events |
| `crates/cron` | Cron schedules/jitter/coalescing, durable jobs + executions ledger, automation entities/actions/leader lease |
| `crates/memory` | Memory model/scope isolation/trust algebra/durable store, lexical retrieval, capture/consolidation/continuity, prompt injection + curated frozen snapshot; tools/config `[memory]`/`/memory` in consumers |
| `crates/pty` | Persistent PTY service core: per-terminal actor/reader/writer/waiter threads, byte-bounded queues, VT state, replay tail, owned snapshots |
| `crates/hooks` | External hook rules (`[[hooks]]`), matcher/dedupe, process runner (stdin JSON, process group, timeout, fail-open), decisions and `hook_decision` events |
| `crates/plugins` | Declarative plugin manifests (validation, permissions, semver engines), install sources, contributions (skills/agents/MCP/hooks/commands/instructions) |
| `crates/sdk` | Harness/Session facade, event cursor, approvals, channels, compaction, auxiliary model routes/observer hooks, schema generation |
| `crates/tui` | Interactive terminal UI (ratatui): trust gate, welcome, editor, footer, pages for `/yolo`, `/model`, `/providers`, `/mcp`, `/skills`, `/help` |
| `apps/cli` | Thin `omnicode` binary — no args opens the TUI; subcommands: session, tools, skills, sdk |

Layer order: `cli → tui → sdk → session → kernel → protocol`, `tools → skills`, `cron`/`mcp`/`memory` standalone
(enforced by `scripts/guard-layering.mjs`).

Planned crates (see `.tmp/STACK.md`): agent, policy, sandbox, egress, providers, daemon.
Planned apps: `apps/web` (Vue 3.6 Vapor), `apps/desktop` (native Rust GPU app — no Electron), `apps/site` (Astro + Starlight).

## Commands

```
cargo check --workspace --all-targets
cargo nextest run --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo deny check
cargo audit
node scripts/guard-file-size.mjs
node scripts/guard-legacy-naming.mjs
node scripts/guard-layering.mjs
node scripts/prompt_surface.mjs --check
omnicode sdk schema --out specs/sdk --check
omnicode daemon schema --out specs/daemon --check
```

## Rules

1. ≤ ~400 lines per file; split before growth.
2. No legacy Kimi/Moonshot naming; no ported old code.
3. Protocol types are the single source of truth; generate TS/OpenAPI from Rust.
4. All durable state goes through the kernel (`wire.jsonl` truth, SQLite index rebuildable).
5. No panics on IO/corruption paths — typed errors (`thiserror`).
6. Security-sensitive constants (hard-deny, approval floors) live in one place and are test-pinned.
7. Every edit updates the affected docs (README / `docs/`) and is committed and pushed to GitHub.
