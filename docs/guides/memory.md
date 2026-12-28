---
title: Memory
description: Scoped memory records, trust algebra, retrieval, review queue and curated snapshot.
---

# Memory

Memory lets the agent retain facts across turns and sessions. It is deliberately conservative:
records are scoped, trust-gated, evidence-checked and never silently injected.

## Enabling

Memory is on by default when both switches are on:

```toml
[experimental]
memory = true

[memory]
enabled = true
dir = "~/.omnicode/memory"
max_content_chars = 4000
```

Environment overrides: `OMNICODE_EXPERIMENTAL_MEMORY`, `OMNICODE_MEMORY_ENABLED`,
`OMNICODE_MEMORY_DIR`, `OMNICODE_MEMORY_MAX_CONTENT_CHARS`. When disabled, no memory tools or
prompt guidance are exposed.

## Scopes

| Scope | Key | Visible to |
| --- | --- | --- |
| `global` | `global` | everyone |
| `workspace` | `workspace:<id>` | matching workspace |
| `repository` | `repository:<id>` | matching repository |
| `session` | `session:<id>` | matching session |
| `channel` | `channel:<id>` | matching channel |

Scope visibility is evaluated against the caller's current workspace, repository, session and
channel ids.

## Trust ladder

`unverified < trusted < verified < system`.

| Actor | to trusted | to verified | to system |
| --- | --- | --- | --- |
| Agent | denied | denied | denied |
| User | allowed | denied | denied |
| Host | allowed | evidence required | allowed |

- Agent-authored memories start `unverified`; the agent can never raise trust.
- User confirmation raises a record to `trusted` (never higher).
- Matching evidence hashes verify a record to `verified`; if a cited file changes, a non-system
  record is demoted to `unverified` and marked `stale`.
- `system` trust is only granted by host/application authority.

## Sensitivity and lifecycle

- `sensitivity = secret` records never enter retrieval results, prompt injection, exports or
  provider requests.
- Statuses: `active`, `superseded`, `expired`, `invalidated`.
- Legal hold blocks destructive mutation (forget/consolidate) but not reads.
- Destructive changes keep a history pre-image (bounded).
- Expiry is honored unless retention is pinned.

## Retrieval and injection

- **Explicit search** (`memory_search`) may include unverified records (default on) and labels
  trust/scope plus `(stale)`. Results report `complete` or `partial` honestly with a reason.
- **Auto-injection** includes only trusted-or-higher, active, non-expired, non-secret records,
  within result/character budgets.
- **Frozen snapshot** — curated `MEMORY.md` (2,200 chars) and `USER.md` (1,375 chars) are captured
  once per session; entries use `§` delimiters and a usage header. Over-limit edits error rather
  than truncating.

## Capture and consolidation

- User preferences are extracted and captured as trusted memories.
- Agent saves are unverified and can cite evidence files (blake3 hashes; staleness on refresh).
- Compaction captures task state (objective, decisions, next step) and session continuity.
- Duplicate consolidation selects a canonical record by trust/updated/id and supersedes the rest.
- A deterministic relevance selector ranks candidates; no model calls are made during capture or
  consolidation.

## Review queue

Agent saves can be queued with `review = true`. Pending items live in `review-queue.json`
(max 200). `/memory pending` lists them; `/memory approve [id]` stores one; `/memory approve`
with no id approves the single pending item.

## Tools

| Tool | Purpose |
| --- | --- |
| `memory_search` | Search with scope/limit, unverified option, honest completeness |
| `memory_save` | Save unverified memory; rejects trust/legal_hold args; secret detection forces `sensitivity=secret`; supports review queue |
| `memory_forget` | Invalidate a memory with an optional reason |
| `memory_manage` | `list`, `show`, `consolidate`, `expire` (confirm is user-only) |
| `memory` | Curated `memory`/`user` target `add`, `patch`, `remove` |

## Slash commands

`/memory list [scope] [status]`, `show <id>`, `confirm <id>`, `forget <id> [reason]`,
`export [path]`, `pending`, `approve [id]`.

## Storage layout

```
<memory dir>/
  memory.json        versioned records + history pre-images
  index.json         derived index
  MEMORY.md          curated agent notes (2,200 chars)
  USER.md            curated user profile (1,375 chars)
  review-queue.json  pending writes
  .memory.lock       single-writer lock
```

Every mutation emits a durable `memory_updated` event with `{id, action, scope, trust, status}`.
