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
  credentials/             managed OAuth tokens (dir 0700)
    omnicode.json          managed account token (mode 0600, atomic writes)
  oauth/
    mcp.json               remote MCP OAuth entries keyed by server URL (dir 0700, file 0600, atomic)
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
    models-dev-capabilities.json optional model image/video capability metadata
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
      history/
        turns.jsonl        file-history turn snapshots (JSON lines, newest kept)
  plugins/
    installed.json         installed plugin records
    managed/<id>/          installed plugin copies
```

## Durability model

- **Truth** is `wire.jsonl` per agent — append-only, hash-chained. Corruption is repaired to the
  valid prefix with a typed correction, never a panic.
- **Derived** is `index/omnicode.db` — SQLite projection with FTS5 for session listing and
  session-transcript search (`search_docs` + `search_fts`, migrated from the legacy `events_fts`
  table on open). It is rebuildable with `omnicode session rebuild-index`, which clears and
  replays every wire log.
- **Blobs** are content-addressed by BLAKE3 (`blobs/<hash>`), written atomically through a temp
  file and rename.
- **Per-service stores** (`memory.json`, `review-queue.json`, `cron.json`, `automations.json`,
  `oauth/mcp.json`, task records) are written atomically (temp file + rename) and versioned.

## Search projection

`search_docs` holds one row per searchable event (`doc_id, session_id, agent_id, seq, kind, role,
ts, text`) and `search_fts` is an external-content FTS5 table (`content='search_docs',
content_rowid='doc_id'`, porter unicode61) kept in sync by insert/delete triggers. Only user
prompts, assistant message text and bounded tool outputs are indexed (notes, tool calls and
deltas are not); tool outputs are capped at 8,000 characters. `PRAGMA user_version` tracks the
search schema (`SEARCH_SCHEMA_VERSION = 2`); opening an older database drops `events_fts` and
reindexes the documents from the projected `events` table. When FTS5 is unavailable, queries fall
back to `LIKE` over `search_docs`.

## Session archives & revert

`session export-zip` writes a ZIP with `manifest.json` (entry sizes + BLAKE3
digests), `meta.json`, `state.json`, per-agent `wire.jsonl` files, plan files,
history records and optional history blobs/global log; encrypted exports are
wrapped in an `OMNICODE-ENC1` envelope (Argon2id + XChaCha20-Poly1305).
`session import-zip` verifies hashes/chains, stages into
`<home>/sessions/.import-*` and swaps atomically, restoring the archived
metadata, wires, plans and blobs. Debug ZIPs are diagnostics only and are not
importable. Revert staging snapshots affected files into the shared CAS before
restoring pre-images across the undone turns and records `session_undone`
markers plus a `note {kind: "session_reverted"}` summary.

## Credentials & managed tokens

Provider API keys live in `credentials.json` (mode 0600). Managed OmniCode account tokens from
`omnicode login` live separately under `credentials/<name>.json` (default `omnicode.json`, mode
0600, parent directory 0700): each save writes a create-new temp file, fsyncs, tightens
permissions and renames atomically; missing or corrupt JSON reads as "no token stored". The
token bundle stores `access_token`, `refresh_token`, `expires_at`, `scope`, `token_type` and
`expires_in`; refreshes re-save atomically. `logout` removes the token, the `managed:omnicode`
API key and the managed provider config entry.

## Media payloads

`ReadMediaFile` stores the processed image/frame payload in the shared
`blobs/<hash>` CAS (BLAKE3, identical payloads dedupe) and returns its hash in
the tool metadata. Source files are read up to the 100 MB media cap; default
reads fit `[image].max_edge_px` and `read_byte_budget` (region/full-resolution
reads use the 3.75 MiB inline budget). Optional model capability metadata can be
placed at `<home>/cache/models-dev-capabilities.json`.

## Memory layout

`memory.json` and `index.json` are versioned (`store_version = 1`). The memory directory can be
moved with `[memory].dir` or `OMNICODE_MEMORY_DIR`. The `.memory.lock` file enforces single-writer
access.

## File history

`<session>/history/turns.jsonl` stores one JSON line per turn that changed files:
`{turn_seq, files:[{path, before_hash?, after_hash?, op}]}`. Snapshot bytes live in the shared
`blobs/<hash>` CAS (BLAKE3), deduped across turns. Maintenance uses a `.lock` file beside the
history directory; orphan project stores are pruned only when the worktree is absent and its parent
directory still matches the recorded `dev`/`ino` identity (so unmounted volumes never lose history).
The optional `GitCheckpointStore` keeps a separate bare repository with shared
`refs/omnicode/checkpoints/<label>` refs and never touches the user's repository index or worktree.

## Session export

`omnicode session export <id>` emits a JSON document containing metadata and events. Import with
`omnicode session import <file>`. Export is a plain document (no binary blobs inlined); the SDK
`export_with_history` / `export_session_with_history` variants optionally add file-history records
and hex-encoded snapshot blobs.

## Spill files

When a tool output exceeds its cap, the full content is written to `tool-spills/` under a
content-addressed name; the tool result reports the path and the model can read it with `Read`.
