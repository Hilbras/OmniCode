---
title: Tools
description: The tool contract, all builtin tools, and how tools are scheduled and approved.
---

# Tools

Tools are the agent's hands. Every tool — builtin, MCP or host-provided — implements the same
contract in `crates/tools`.

## Contract

A tool declares:

- `ToolMeta` — name, aliases, description, JSON-Schema parameters, `read_only`, `destructive`,
  `concurrent_safe`, `side_effect`, `disclosure`, `max_output_bytes`, optional `output_schema`.
- `accesses(args)` — file/network accesses used by the scheduler for conflict detection.
- `execute(args, ctx)` — returns a model-visible `ToolResult` (errors are results, never thrown
  into the loop).

The scheduler runs non-conflicting calls concurrently (bounded), dedupes identical read-only calls
within a turn, serializes conflicting calls, and truncates or spills large output to a managed spill
directory (`<home>/tool-spills`). Read-only tools are cached per turn.

`side_effect` values: `none`, `session`, `workspace`, `external`, `all`. `disclosure` controls
deferred tools (MCP servers marked `deferred` stay hidden until `SelectTools` activates them).

## Builtin tools (44)

### Files & search

| Tool | Read-only | Purpose |
| --- | --- | --- |
| `Read` | yes | Read a file (line range, encoding detection, read-before-write cache) |
| `ReadMediaFile` | yes | Read an image (PNG/JPEG/WebP/GIF first frame) or video frame: decode/resize/region crop/full resolution within byte budgets, 100 MB cap, CAS blob storage, model `image_in`/`video_in` gating |
| `Write` | no | Create or overwrite a file |
| `Edit` | no | Apply exact string edits |
| `ApplyPatch` | no | Apply a unified diff/patch |
| `Glob` | yes | Find files by glob pattern |
| `Grep` | yes | Search file contents with regex |
| `SearchSessions` | yes | Search past session transcripts with filters, snippets, pagination, browse-around (`around` message id) and optional auxiliary-model summary |
| `RestoreFile` | no | Restore files to pre-turn state from session history (requires `[experimental] file_restore`) |
| `NotebookEdit` | no | Edit notebook cells |

### Code intelligence

| Tool | Read-only | Purpose |
| --- | --- | --- |
| `Lsp` | yes | Query a language server: `diagnostics`, `hover`, `definition`, `references`, `document_symbols`, `workspace_symbols` (1-based line/character; servers resolved from project markers and overridden in `.omnicode/lsp.toml`; typed unavailable when no server/command is present). See [LSP tooling](lsp.md) |

### Shell

| Tool | Read-only | Purpose |
| --- | --- | --- |
| `Bash` | no | Run a shell command (policy + sandbox + optional background) |

### Planning & interaction

| Tool | Read-only | Purpose |
| --- | --- | --- |
| `AskUserQuestion` | yes | Ask the user 1–4 multiple-choice questions |
| `EnterPlanMode` | no | Enter read-only plan mode |
| `ExitPlanMode` | no | Present the plan for approval |
| `TodoList` | no | Replace or query the todo list |
| `CreateGoal` / `GetGoal` / `UpdateGoal` / `SetGoalBudget` | mixed | Autonomous goal lifecycle and budget |
| `NotifyUser` | yes | Send a progress update to the user |
| `RequestPermissions` | no | Request elevated permissions |
| `SelectTools` | no | Activate deferred tools |
| `NewContextWindow` | no | Request a fresh context window |
| `GetContextRemaining` | yes | Report remaining context budget |
| `ArtifactRecord` / `SourceRecord` | no | Record durable artifacts and sources |

### Background work & scheduling

| Tool | Read-only | Purpose |
| --- | --- | --- |
| `TaskList` | yes | List background tasks |
| `TaskOutput` | yes | Read task output (tail/preview) |
| `TaskStop` | no | Stop a task |
| `WaitFor` | yes | Wait for a task (or all) with a timeout |
| `CronCreate` / `CronList` / `CronDelete` | mixed | Per-session scheduled prompts |
| `AutomationCreate` / `AutomationList` / `AutomationPause` / `AutomationResume` / `AutomationDelete` | mixed | Durable home-level automations |

### Delegation

| Tool | Read-only | Purpose |
| --- | --- | --- |
| `Agent` | no | Spawn, list, steer, stop or continue subagents |
| `AgentSwarm` | no | Launch a parallel swarm of subagents over items |

### Workspace & git

| Tool | Read-only | Purpose |
| --- | --- | --- |
| `WorktreeCreate` / `WorktreeList` / `WorktreeRemove` | mixed | Git worktrees |

### Memory (when enabled)

| Tool | Read-only | Purpose |
| --- | --- | --- |
| `memory_search` | yes | Search stored memories (unverified included by default) |
| `memory_save` | no | Save an unverified agent memory |
| `memory_forget` | no | Invalidate a memory |
| `memory_manage` | no | List, show, consolidate or expire memories |
| `memory` | no | Curated `MEMORY.md` / `USER.md` add/patch/remove |

### Host-provided and skill tools

| Tool | When listed |
| --- | --- |
| `Skill` | When skills are discovered |
| `WebSearch` | When the host supplies a web-search port |
| `FetchURL` | When the host supplies a URL-fetch port |

## MCP tools

MCP servers expose tools named `<server>__<tool>` (normalized to the model-safe naming scheme).
Each server's config can enable or disable tools with `enabled_tools`/`disabled_tools`; a server
marked `deferred` hides its tools until `SelectTools` activates them.

## Tool output

Large outputs are truncated to the tool's cap and spilled to a content-addressed file under
`<home>/tool-spills`; the tool result reports the spill path. The SDK and TUI show the preview;
the model can read the spill file with `Read` if needed.

## Adding a tool

1. Add a module under `crates/tools/src/builtins/` implementing the tool contract.
2. Register it in `builtins::register_all` (or a conditional registrar like `register_memory`).
3. Add a test under `crates/tools/tests/` covering schema, validation and output.
4. If the tool needs host services, define a port in `crates/tools/src/` and inject it through
   `ToolContext`.
