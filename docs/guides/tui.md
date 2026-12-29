---
title: Terminal UI
description: Keys, panels, slash commands, approvals and the interactive terminal interface.
---

# Terminal UI

Running `omnicode` with no subcommand opens the full-screen terminal interface. It needs a real
TTY on stdin and stdout; otherwise it prints a hint and exits.

## Layout

From top to bottom the screen shows:

1. **Welcome box** — identity, model, permission mode, session summary.
2. **Transcript** — user messages, assistant markdown, thinking blocks, tool cards, subagent cards,
   task cards, cron cards, shell input/output, notices and errors.
3. **Activity pane** — spinner and current phase while a turn runs (hidden when idle).
4. **Inline band** — one of: approval panel, question dialog, an open page (trust, model, providers,
   MCP, skills, subagents, tasks, memory, help, sessions, swarm/goal prompts), or the editor.
5. **Queue pane** — messages queued while busy.
6. **Footer** — model, effort, permission mode, context usage, session title, mode badges and
   rotating tips.

## Keyboard shortcuts

Core shortcuts (the `/help` page shows this list):

| Key | Action |
| --- | --- |
| `Enter` | Submit the prompt, shell command or slash command |
| `Esc` | Close a page/dialog, clear input, or interrupt a running turn |
| `Ctrl+C` | Cancel a running turn or compaction; on idle input, clear the draft; press twice within 2 s to exit |
| `Ctrl+D` | Exit on empty input when no page is open |
| `Ctrl+O` | Toggle tool output / thinking / compaction summary expansion |
| `Ctrl+T` | Expand or collapse a truncated todo panel |
| `Ctrl+S` | Steer — inject the queued items and the draft into the running turn |
| `Ctrl+B` | Background a running `!` shell command |
| `Ctrl+N` | Focus/toggle the `NotifyUser` updates panel |
| `Ctrl+E` | Open the full-screen approval preview |
| `Shift+Tab` | Toggle plan mode |
| `Tab` | Accept the highlighted slash completion |
| `PageUp` / `PageDown` | Page the transcript (4-line overlap) |
| `Home` / `End` | Jump to top/bottom of the transcript when it can scroll |
| `↑` | Recall the last queued item when the draft is empty; move through completion items when the slash popup is open |
| `↓` | Move down the completion list |
| `←` / `→` / `Home` / `End` | Cursor movement in the editor |
| `Backspace` / `Delete` | Edit the draft |

### Approval panel

When a tool call needs approval, the panel shows the action, arguments (truncated with a hint) and
four choices:

1. `Approve once`
2. `Approve for this session`
3. `Reject`
4. `Reject with feedback`

Use `↑/↓` or `1–4` to choose, `Enter` to confirm, `Ctrl+E` to open a full-screen preview, and
`Esc` to dismiss. `Approve for this session` records a fingerprint so the same action is not asked
again in that session.

### Shell mode

Type `!` at an empty prompt to enter shell mode. The command runs in the workspace directory through
the session task manager (so it appears in `/tasks`). While it runs, `Ctrl+B` moves it to the
background. Submitting the command exits shell mode.

### Slash completion

Typing `/` opens a live completion list. It filters as you type, completes command names and leading
arguments, and accepts with `Tab` or `Enter` (Enter also submits).

## Pages

| Slash command | Page / behavior |
| --- | --- |
| Trust gate (first run) | Folder trust gate — Trust and continue, or Exit |
| `/permission`, `/yolo`, `/auto` | Permission mode picker |
| `/model` | Model picker |
| `/provider`, `/providers` | Provider manager (add / delete / refresh) |
| `/skills` | Skill browser |
| `/subagents` | Subagent profile browser |
| `/tasks` | Task browser, detail/preview, agent activity viewer, stop |
| `/memory` | Memory review page (`c` confirm, `f` forget, `r` refresh, `Enter` detail) |
| `/plugins` | Plugin manager (list, toggle, update, remove, reload) |
| `/mcp` | MCP server manager |
| `/sessions`, `/resume` | Session picker (resume / delete) |
| `/help` | Shortcuts and slash commands |
| `/swarm` | Toggle swarm mode or start one task in swarm mode |
| `/goal` | Start or manage an autonomous goal |
| `/add-dir [path\|list]` | Add or list additional workspace directories (remembered in `.omnicode/local.toml`) |
| `/restore [turn] [--force]` | Restore files from a file-history turn (requires `[experimental] file_restore`) |

### Task browser keys

`/tasks` shows background tasks and scheduled rows. `Tab` toggles the `ALL` / `ACTIVE` filter;
`↑/↓` or `j/k` move; `Enter` or `o` opens detail/output; `s` asks to stop the selected task
(`y`/`n`); `q` or `Esc` closes. If an activity viewer is open, `↑↓`, `PgUp/PgDn`, `g/G` and `Ctrl+O`
navigate, and `Q`/`Esc` returns.

### Plugins page keys

`/plugins` lists installed plugins. `Space` toggles enabled, `u` updates from
the original source, `d` then `y`/`n` removes, `r` reloads, `Esc`/`q` closes.

### Memory page keys

`/memory list` opens the memory page. `↑/↓` or `j/k` move, `Enter` opens the record detail, `c`
confirms the selected unverified record, `f` forgets the selected active record, `r` refreshes,
`q`/`Esc` closes.

## Approvals and questions

- **Approval panel** — for tool calls that need user consent under the active permission mode.
- **AskUserQuestion dialog** — for model-initiated multiple-choice questions. `Esc`/`Ctrl+C` dismiss;
  `Ctrl+O` toggles detail.
- **Loop-guard confirmation** — when a loop guard trips, `Esc` continues without stopping the turn;
  Stop cancels it.
- **Plan approval** — `ExitPlanMode` opens the approval flow with plan options when provided.

## Queueing and steering

While a turn or shell command is running, submitted input is queued (shown in the queue pane above
the editor). `Ctrl+S` steers the queued prefix and the draft into the running turn immediately. `↑`
on an empty draft recalls the last queued item. When the turn ends, the oldest queued item drains
automatically.

## Themes

`/theme` switches between `dark` and `light`. The palette drives the transcript, chrome, footer,
pages and panels.
