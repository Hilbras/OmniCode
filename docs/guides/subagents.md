---
title: Subagents & swarm
description: Agent profiles, delegation, background subagents, live control and swarm mode.
---

# Subagents & swarm

Subagents let the main agent delegate work to isolated child agents. Each child has its own wire
log, context and profile tool allowlist; the parent sees only the child's final handoff (or a
background result message).

## Builtin profiles

| Profile | Tools | Use for |
| --- | --- | --- |
| `coder` | All except `Agent`, `AgentSwarm` | Any delegated task that must modify code |
| `explore` | Read, Grep, Glob, Bash, NotifyUser, WebSearch, FetchURL, memory_search | Fast read-only codebase exploration |
| `plan` | Read, Grep, Glob, NotifyUser, WebSearch, FetchURL, memory_search | Read-only implementation planning |

Profiles can be overridden or added with agent Markdown files.

## Agent files

Agent files are Markdown with YAML frontmatter describing name, description, tools, disallowed
tools, subagents and body. Discovery order (higher wins): explicit (`--agent-file`) > project
(`.omnicode/agents`, `.agents/agents`) > extra dirs (`OMNICODE_EXTRA_AGENT_DIRS`) > user
(`<home>/agents`, `~/.agents/agents`) > builtin. Replacing a builtin requires `override: true`.

## Delegation

The `Agent` tool supports:

- **Single spawn** — `prompt` + `description` (3–5 words), optional `subagent_type`, `model`,
  `resume`, `run_in_background`, `images`.
- **Batch** — `tasks: [{goal, context?, output_schema?, images?, group?}]`, run in parallel up to
  `max_concurrent_children`; `output_schema` is validated with one bounded correction retry.
- **Live control** — `action`: `spawn` (default), `list`, `steer`, `stop`, `continue`.
  `steer` queues a course correction at the child's next tool result; `stop` ends a child and
  returns its partial result; `continue` resumes a finished child on its existing context.
- **Resume** — `resume: <agent_id>` keeps the original type and model.

Top-level spawns default to background: results arrive as synthetic user messages. Pass
`run_in_background = false` for a foreground wait. Orchestrator children wait by default.

Children inherit the parent tools minus blocked tools; nested delegation is depth-derived (`leaf`
vs `orchestrator`). Depth and concurrency limits come from `[subagent]`:

```toml
[subagent]
timeout_ms = 7200000
max_concurrent_children = 10
max_spawn_depth = 1
orchestrator_enabled = true
auto_resume = false
```

## Swarm mode

`/swarm` toggles swarm mode (or `/swarm <task>` runs one task in swarm mode). In swarm mode the
agent is guided to use `AgentSwarm` with a prompt template and an `items` array, launching up to
128 subagents with queued starts. `AgentSwarm` must be the only tool call in its model response.
The TUI shows a swarm panel with member status, progress and controls.

`[swarm]` sets `timeout_ms` and `max_concurrency` (env `OMNICODE_AGENT_SWARM_MAX_CONCURRENCY`).

## Events

The parent log records `agent_spawned`, `agent_completed` and `agent_failed` with agent id, type,
description, model, depth, role and result preview. The TUI projects these into subagent cards and
the background in-place updates.

## Compaction

A subagent snapshot is included in compaction recovery sections so a resumed session knows which
children ran and what they returned.
