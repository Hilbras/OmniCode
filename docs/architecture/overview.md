---
title: Architecture overview
description: Crate map, layering, data flow and durability model.
---

# Architecture overview

OmniCode is a Cargo workspace with 26 crates and a thin CLI binary. Layering is enforced by
`scripts/guard-layering.mjs`.

## Crate map

```
          apps/cli
             │
            tui
             │
            sdk ────────────────┬─────────┬──────────┬──────────┐
             │                  │         │          │          │
   protocol ← kernel ← session  cron    memory     subagent   hooks
             │                     │                     │
          config                 tools ─── skills         agent ─── providers ─── egress
             │                     │        │              │
         prompt                 sandbox   mcp         shell-policy
```

Lower layers never import higher ones. Leaf crates (`prompt`, `protocol`, `config`, `cron`,
`memory`, `skills`, `mcp`, `egress`, `sandbox`, `shell-policy`, `hooks`, `media`, `lsp`) have no dependency cycles.

| Crate | Responsibility |
| --- | --- |
| `protocol` | Wire contract: event records, ids, versions, JSON Schema |
| `kernel` | Append-only wire log (BLAKE3 chain), blob CAS, SQLite/FTS5 index + searchable event-text projection, replay |
| `session` | Session lifecycle: create/open/fork/undo/export/import |
| `config` | Layered TOML config (global → project → org → managed) + ordered `[policy]` statements |
| `prompt` | Layered system prompt assembly, AGENTS.md/SYSTEM.md/SOUL.md, reminders |
| `tools` | Tool contract, registry, scheduler, truncation/spill, builtin tools |
| `skills` | SKILL.md parser, discovery, trust, catalog, activation, scan, lock |
| `mcp` | MCP client, config, policy, naming, grants, stdio + Streamable HTTP + legacy SSE transports, pool with list_changed refresh, OAuth store, elicitation fail-closed policy, typed resources/prompts shapes |
| `egress` | Policy-checked HTTP/SSE client over rustls, local per-run egress broker (token, host allowlist, server-side credential injection, DNS pinning), resolver abstraction |
| `auth` | Managed OmniCode account: OAuth device flow, 0600 atomic token store, region endpoints, provider provisioning, API-key login, userinfo/usage |
| `providers` | 5 wire adapters (OpenAI Chat/Responses, Anthropic, Google GenAI, Vertex AI) + 18 presets, wire inference, cache planning, auxiliary routes, credential pool, fallback ladder, stream watchdog, model metadata/capability resolution, custom headers and reasoning replay |
| `sandbox` | Linux backends (bubblewrap, Landlock, seccomp-bpf, `bwrap+landlock` helper, cgroup v2 limits), macOS Seatbelt profile/plan/probe, Windows AppContainer/Job builder/probe, per-backend probes, selection and `deny_read_paths` |
| `shell-policy` | Tree-sitter-bash parsing, dangerous-command guard, exec policy |
| `agent` | Turn state machine: prompt → model → tools → settle; policy algebra, statement gates + path case matching |
| `subagent` | Profiles, agent files, discovery, model pool, runner |
| `tasks` | Background task supervision, records, notifications, WaitFor |
| `cron` | Schedules, jitter, coalescing, durable jobs, automations |
| `memory` | Records, scopes, trust algebra, retrieval, curated snapshot |
| `hooks` | Hook rules, matcher, process runner, decisions |
| `history` | Content-addressed file snapshots, bounded diffs, restore, retention, store lock/orphan guard, optional git checkpoints |
| `media` | Image decode/resize/region crop/budget compression, media type sniffing, video limits and first-frame extraction fallback |
| `lsp` | Language-server stdio JSON-RPC client and per-workspace pool, server defaults + `.omnicode/lsp.toml` overrides, code-intelligence formatting and bounds |
| `sdk` | Harness/Session facade, event cursor, approvals, JSON-RPC, compaction, auxiliary routes and observer hooks, history wiring, session search + live tail + summary, LSP pool/port wiring, archive/transfer/revert staging, usage accounting/budget stops, fresh-window context control, schema |
| `daemon` | Local axum server over UDS + loopback: per-start token/password auth, `read`/`interactive`/`admin` grants, session cookies, Host/Origin/CORS admission, body/rate limits, structured envelope, health/meta/version routes, graceful shutdown |
| `tui` | Interactive terminal UI (ratatui) |

## Data flow

```
user prompt
   │
   ▼
session append prompt_submitted ──► wire.jsonl (BLAKE3 chain) ──► SQLite index
   │
   ▼
runtime: build history + system prompt + tool specs
   │
   ▼
agent loop: model call (egress → provider) ──► streamed events
   │                                   │
   │              ┌────────────────────┴───────────────────┐
   │              ▼                                        ▼
   │        tool batch                                  compaction
   │   policy statements → policy → hooks → approval → scheduler  summary + recovery footer
   │              │
   │              ▼
   │        tool results + post-tool hooks
   │
   ▼
loop until final answer, stop, cancel or guard
   │
   ▼
durable notes, goal accounting, task notifications
```

The model-facing history is rebuilt from durable events; the wire log is the single source of
truth. The SQLite index is derived and can be dropped and rebuilt.

## Protocol as source of truth

`crates/protocol` owns event kinds, ids (`SessionId`, `AgentId`), versions (`WIRE_VERSION = 1`,
`PROTOCOL_VERSION = 0.1.0`) and JSON Schemas. The SDK contract (`specs/sdk/sdk-contract.json` +
`sdk-types.ts`) is generated from Rust types; `--check` fails on drift. Prompt-surface snapshots
(`specs/prompt-surface/`) pin the model-facing surface.

## Durability model

- Kernel `wire.jsonl` is the truth; `session.json` is a cache; SQLite is a projection.
- Execution claims (`execution_claimed`/`execution_released`) are folded from the
  main log: a crash leaves a claim active for bounded startup recovery
  (`Harness::recover_claimed`) that fails orphan tool calls and delivers a
  durable continuation.
- `SessionHandle::log_after(after, follow)` subscribes before replay and emits
  one `log_sync` marker at the captured watermark; live-only deltas never
  replay.
- Large outputs go to the content-addressed blob store under `blobs/`.
- Service stores (memory, cron, tasks, review queue) are atomic JSON files with version fields.
- Corruption is handled with typed errors; replay repairs to the valid prefix.

## Error and limit discipline

- No panics on IO or corruption; libraries use `thiserror` typed errors.
- Security constants and limits live in one place (`crates/*/src/limits.rs`) and are pinned by
  tests.
- Files stay small (≤ ~400 lines) to keep the codebase readable and easy to edit.
