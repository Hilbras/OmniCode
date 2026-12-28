---
title: Compaction
description: Context compaction, handoff summaries, recovery footers and per-request projection.
---

# Compaction

When the conversation approaches the model's context window, OmniCode compacts it into a handoff
summary and keeps a recent-context window.

## Automatic compaction

Auto-compaction runs before a turn when the history nears the window (`[compaction].auto = true`
by default). It requires a known window: `[model].context_window` or the cached catalog limit for
the active model alias.

The summary call uses the session model (or `[compaction].model`) and a structured handoff prompt.
Overflow responses are retried with a shrunk history, then flattened, then oldest-dropped.

## Manual compaction

`/compact [instruction]` runs a manual compaction with an optional instruction. `/compact` is also
available in the TUI; the compaction block shows progress and can be cancelled with `Esc`/`Ctrl+C`.

## Lifecycle events

Compaction records `compaction_started`, `compaction_applied` and `compaction_completed`
(`compaction_cancelled` on failure). `PreCompact` and `PostCompact` hooks fire around the run.

## Handoff summary

The summary follows a structured shape: objective, work state, decisions, files and next steps.
Recovery footer sections include:

- State reminder (goal, todos, active tasks)
- Recently touched files
- Subagent snapshot
- Context recovery pointer to the wire log line range

## Recent context and microcompaction

- A recent-context token budget (`keep_tokens`, default 30,000) keeps the newest messages, with
  per-tool-output character caps (`tool_output_max_chars`, default 4,096).
- Per-request projection runs on a clone of the history: microcompaction evicts old tool results
  and stale tool-result clearing drops outdated results (`clear_tool_results`, default true). The
  durable history is never rewritten.

## Config

```toml
[compaction]
auto = true
model = "fast"                 # optional summary model alias
keep_tokens = 30000
tool_output_max_chars = 4096
clear_tool_results = true
```

Environment overrides: `OMNICODE_COMPACTION_AUTO`, `OMNICODE_COMPACTION_MODEL`,
`OMNICODE_COMPACTION_KEEP_TOKENS`, `OMNICODE_COMPACTION_TOOL_OUTPUT_MAX_CHARS`,
`OMNICODE_COMPACTION_CLEAR_TOOL_RESULTS`.

## Memory capture

After a compaction is applied, task state is captured into memory (best effort) and a
`memory_updated` event is recorded when memory is enabled.
