---
title: Data & storage
description: Where OmniCode keeps state, what is durable, and how to rebuild indexes.
---

# Data & storage

Everything lives under the OmniCode home directory (default `~/.omnicode`, override with
`--home` or `OMNICODE_HOME`).

```
<home>/
  config.toml              layered configuration
  credentials.json         provider API keys (mode 0600)
  mcp.json                 MCP server definitions
  trust.json               trusted folders
  SOUL.md                  optional reply-style guide (≤ 4 KiB)
  SYSTEM.md                optional system prompt override
  tool-spills/             content-addressed truncated tool outputs
  memory/                  memory store (configurable with [memory].dir)
    memory.json            versioned records + history pre-images
    index.json             derived index
    MEMORY.md              curated agent notes (2,200 chars)
    USER.md                curated user profile (1,375 chars)
    review-queue.json      pending memory writes
    .memory.lock           single-writer lock
  cron/
    automations.json       durable home-level automations
    .leader.lease          automation leader lease
    .tick.lock             cron tick lock
  cache/
    models-dev-limits.json models.dev context-window cache
    context-lengths.json   explicit/provider context lengths + probe cooldown
  index/
    omnicode.db            SQLite projection (WAL + FTS5)
  blobs/
    <hash>                 BLAKE3 content-addressed blobs
  sessions/
    <id>/
      session.json         cached session metadata
      agents/
        main/
          wire.jsonl       append-only event log (BLAKE3 chain)
          plans/plan.md    plan-mode plan file
        <agent-id>/
          wire.jsonl       subagent event log
      tasks/
        <task-id>.json     durable task record
        <task-id>.log      task output log
      cron.json            per-session cron jobs
      cron-executions.json cron executions ledger
  plugins/
    installed.json         installed plugin records
    managed/<id>/          installed plugin copies
```

## Durability model

- **Truth** is `wire.jsonl` per agent — append-only, hash-chained. Corruption is repaired to the
  valid prefix with a typed correction, never a panic.
- **Derived** is `index/omnicode.db` — SQLite projection with FTS5 for session listing and event
  search. It is rebuildable with `omnicode session rebuild-index`.
- **Blobs** are content-addressed by BLAKE3 (`blobs/<hash>`), written atomically through a temp
  file and rename.
- **Per-service stores** (`memory.json`, `review-queue.json`, `cron.json`, `automations.json`,
  task records) are written atomically (temp file + rename) and versioned.

## Memory layout

`memory.json` and `index.json` are versioned (`store_version = 1`). The memory directory can be
moved with `[memory].dir` or `OMNICODE_MEMORY_DIR`. The `.memory.lock` file enforces single-writer
access.

## Session export

`omnicode session export <id>` emits a JSON document containing metadata and events. Import with
`omnicode session import <file>`. Export is a plain document (no binary blobs inlined).

## Spill files

When a tool output exceeds its cap, the full content is written to `tool-spills/` under a
content-addressed name; the tool result reports the path and the model can read it with `Read`.
