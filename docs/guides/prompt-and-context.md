---
title: Prompt & context
description: How the system prompt is assembled, instructions as deltas, and context reminders.
---

# Prompt & context

The system prompt is assembled deterministically from layered inputs so the cacheable prefix stays
stable across turns.

## Layers

1. **Identity** — product name and slug (`[identity]`, default `OmniCode` / `omnicode`).
2. **Base behavior** — the built-in prompt templates (tools guide, coding guidance, context
   management, reply style).
3. **Workspace context** — environment facts (OS, shell, cwd, date).
4. **AGENTS.md** — discovered from the workspace (root and subdirectories; subdirectory hints are
   injected lazily when the agent reads files in those directories).
5. **Skills listing** — the progressive skill catalog within its token budget.
6. **Plugin sections** — contributed prompt sections (planned with plugins).
7. **Memory guidance** — when memory is enabled: guidance plus the frozen curated snapshot and
   retrieved memory block.
8. **SYSTEM.md override** — an optional `$OMNICODE_HOME/SYSTEM.md` template replaces/extended the
   default template with the full variable table.
9. **SOUL.md style guide** — an optional `$OMNICODE_HOME/SOUL.md` (≤ 4 KiB) appended as a reply
   style guide.

Plan mode appends a plan-mode reminder with the plan file path after the cacheable base prompt.

## Instructions as value deltas

Instruction sources (identity, AGENTS.md, skills, plugins) are committed as an atomic
`instructions_updated` event when they change. The prompt is rendered from stored baseline values
when present, keeping the cached prefix stable; a chronological system-role notice tells the model
what changed.

## Reminders

Durable reminders are injected as user-role rows before a turn:

- Date reminder on the first turn and when the UTC date changes.
- Stale-todo reminder when the todo list is stale.
- Active goal reminder.
- Swarm mode enter/exit guidance.
- Hook context (`UserPromptSubmit` output).
- Guard reminders from the loop (repeat, text loop, stall).

## Prompt surface

The model-facing surface (system prompt + canonical tool schemas) is snapshotted for a matrix of
surfaces (`cli`, `tui`, `web`, `acp`, `cron`) × model families (`anthropic`, `openai`, `google`) ×
code-workspace flag — 30 cases under `specs/prompt-surface/`. `node scripts/prompt_surface.mjs
--check` fails on drift.
