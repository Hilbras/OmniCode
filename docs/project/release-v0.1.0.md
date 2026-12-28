---
title: Release v0.1.0
description: First public release — Rust runtime core, terminal UI, SDK and docs.
---

# OmniCode v0.1.0

The first public release of OmniCode: a local-first, Rust-native coding agent runtime.

## Highlights

- **Rust workspace** — 20 crates: protocol, kernel, session, config, prompt, tools, skills, MCP,
  egress, providers, sandbox, shell-policy, agent, subagent, tasks, cron, memory, hooks, SDK, TUI.
- **Durable sessions** — BLAKE3 hash-chained `wire.jsonl` per agent, blob CAS, rebuildable
  SQLite/FTS5 projection, fork/undo/export/import.
- **Agent loop** — streaming providers (OpenAI Chat/Responses, Anthropic, Google GenAI), retries,
  loop guards, steering, cancellation, approvals and plan mode.
- **41 builtin tools** — files, search, shell, planning, goals, background tasks, cron,
  automations, subagents, swarm, worktrees, memory.
- **Terminal UI** — full-screen ratatui app with trust gate, transcript, markdown, tool cards,
  approvals, pages and live panels.
- **Runtime services** — subagents, supervised tasks, cron/automation, memory with trust algebra,
  external hooks (20 events).
- **SDK** — `Harness`/`SessionHandle`, JSON-RPC 2.0 over stdio, generated schema and TypeScript
  contract.
- **Security** — permission modes, hard-deny paths, tree-sitter-bash guard, exec policy,
  bubblewrap sandbox, rustls egress broker.

## Stats

- 1,001 tests passing
- clippy `-D warnings`, fmt, file-size/legacy-naming/layering guards, prompt-surface snapshots and
  SDK schema drift clean

## Install

Build from source:

```bash
cargo build --release -p omnicode
./target/release/omnicode --help
```

Release archives are attached to the GitHub release for Linux (`x86_64-unknown-linux-gnu` and
`aarch64-unknown-linux-gnu`): `omnicode-<target>.tar.gz` with a `.sha256` checksum.

## Documentation

- [Getting started](../guides/getting-started.md)
- [Terminal UI](../guides/tui.md)
- [Configuration](../reference/configuration.md)
- [Architecture overview](../architecture/overview.md)
- [Roadmap](roadmap.md)
