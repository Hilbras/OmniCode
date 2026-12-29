---
title: Compaction
description: Context compaction, handoff summaries, recovery footers and per-request projection.
---

# Compaction

When the conversation approaches the model's context window, OmniCode compacts it into a handoff
summary and keeps a recent-context window.

## Prune-before-summary and summary fallback

Compaction runs in a fixed order:

1. **Prune old tool results** deterministically (no model call) inside the
   protected head/tail boundaries. Large middle tool results are replaced in
   the summary request with compact stubs (`[tool result pruned: ...]`); the
   durable history is never mutated by pruning, and nothing is committed
   until `compaction_applied`.
2. **Select boundaries** using `protect_first` (3) / `protect_last` (20);
   `--aggressive` omits recent context and uses a small prune tail.
3. **Structured summary** via the summary model with the ordered ladder:
   primary (`[auxiliary.compression]` → `[compaction].model` → session/auto),
   configured `[[auxiliary.compression.fallback_chain]]` entries, then the
   main/session model when `fallback_to_main` is true (default), with a
   shrunk-history retry between attempts (up to 8 candidates); repeated
   failures/stalls end with a deterministic structured fallback summary
   instead of failing compaction. Each summary attempt emits observer-only
   `pre_auxiliary_call` / `post_auxiliary_call` events and never fires
   main-loop hooks.
4. **Overflow retry**: if a turn fails with a provider context-overflow
   error before any durable model/tool output, OmniCode compacts once
   (`source: "overflow"`) and retries the turn. A second overflow in the same
   turn is terminal.

The compaction engine is behind a small `ContextEngine` trait
(`prepare` + `fallback_summary`) so a future plugin engine can replace the
default pruning/summary policy without changing lifecycle events.

## Automatic compaction

Auto-compaction runs before a turn when the history nears the window (`[compaction].auto = true`
by default). It requires a known window: `[model].context_window` or the cached catalog limit for
the active model alias.

The summary call uses the session model (or `[auxiliary.compression]` / `[compaction].model`) and a
structured handoff prompt. Overflow responses are retried with a shrunk history, then flattened,
then oldest-dropped.

## Usage anchor and dual-layer thresholds

Auto-compaction is gated by provider-reported usage instead of a raw heuristic
whenever possible:

- **Usage anchor** — after a provider response with usage, a durable
  `note {usage_anchor: {prompt_tokens, completion_tokens, content_fingerprint,
  message_count, ts}}` is recorded. The provider's prompt+completion tokens
  price the history prefix identified by the content fingerprint; messages
  appended since are added as a rough delta. The anchor survives restart/reload
  and is cleared by compaction, explicit reset/clear, undo/fork and native
  compaction. A stale or tampered fingerprint fails closed to the heuristic.
- **Dual layers** — the agent compressor triggers at 50% of the window by
  default (configurable via `[compaction].trigger_ratio` and per-model
  `[compaction].models`), while gateway/session hygiene is an 85% safety net
  that only fires once the history has at least 4 messages.
- **Defer to real usage** — without an anchor, a rough estimate over threshold
  waits one request for provider evidence
  (`should_defer_preflight_to_real_usage`) instead of compacting eagerly. The
  deferral stops when the provider proves it omits usage (heuristic fallback
  stays) or when a real reading already met the threshold; right after a
  compaction it waits one request to re-anchor.
- **Small windows** — windows under 512K use a raised trigger floor of 75%;
  the trigger is `floor(window * ratio)` floored at `min_context` (default
  64,000 tokens), with the floor capped at 85% of the window when binding.
  `protect_first` (3) and `protect_last` (20) bound protected head/tail
  messages for compression boundaries.
- **Overflow cooldown** — a provider-proven context overflow records a durable
  cooldown note (default 300s) that blocks automatic compression until it
  expires or a compaction completes; it is disabled with
  `overflow_cooldown_secs = 0`.

## Manual compaction

`/compact` shares one parser across the TUI, CLI and SDK:

```
/compact [here [N]] [--preview] [--aggressive] [focus text]
```

- `here [N]` / `up to here [N]` keeps the newest N real-user exchanges
  verbatim (default 2, clamped 1–100) and summarizes everything older; the
  tail is rejoined after the new summary. An empty split falls back to full
  compaction.
- `--preview` (alias `--dry-run`) reports what would be compressed, pruned
  and protected without touching history or writing events.
- `--aggressive` omits recent context and prunes tool results more strongly.
- Remaining words become the focus instruction for the summary model.

In the TUI preview prints an info entry and does not start the compaction
worker; real runs still show the compaction block and can be cancelled with
`Esc`/`Ctrl+C`. CLI: `omnicode session compact <id> here 1 --preview focus tests`.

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
trigger_ratio = 0.50           # agent compressor ratio
hygiene_ratio = 0.85           # session hygiene safety net
protect_first = 3
protect_last = 20
min_context = 64000
overflow_cooldown_secs = 300

[compaction.models]
"local:test-model" = 0.60      # longest match wins; provider-scoped tie-break
"song" = 0.75
```

Environment overrides: `OMNICODE_COMPACTION_AUTO`, `OMNICODE_COMPACTION_MODEL`,
`OMNICODE_COMPACTION_KEEP_TOKENS`, `OMNICODE_COMPACTION_TOOL_OUTPUT_MAX_CHARS`,
`OMNICODE_COMPACTION_CLEAR_TOOL_RESULTS`, `OMNICODE_COMPACTION_TRIGGER_RATIO`,
`OMNICODE_COMPACTION_HYGIENE_RATIO`.

## Context-length cache

Model windows resolve from `<home>/cache/context-lengths.json` (plus the
models.dev cache and a built-in static table):

1. explicit override (`[model].context_window` or explicit cache entry)
2. provider-confirmed entry with provenance (probe/API evidence)
3. static table (models.dev cache, then built-in model families)

Provider probes use a 5-minute failure cooldown before retrying, and cache
writes are atomic and provenance-preserving (an explicit override is never
downgraded by a provider refresh).

## Memory capture

After a compaction is applied, task state is captured into memory (best effort) and a
`memory_updated` event is recorded when memory is enabled.
