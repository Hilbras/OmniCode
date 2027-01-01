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
   MCP, skills, subagents, tasks, memory, plugins, settings, experiments, connectors, editor,
   restore, help, sessions, swarm/goal prompts), or the editor.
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
| `Ctrl+D` | Exit on empty input (no page/approval open); press twice within 2 s to confirm |
| `Shift+Enter` / `Ctrl-J` | Insert a newline in the editor without submitting |
| `Ctrl+G` | Edit the current draft in an external editor (`tui.toml` `editor` > `$VISUAL` > `$EDITOR`) |
| `Ctrl--` | Undo the last input edit (draft/cursor history) |
| `Esc Esc` | On idle empty input, open the undo selector for previous prompts |
| `Ctrl+O` | Toggle tool output / thinking / compaction summary expansion |
| `Ctrl+T` | Expand or collapse a truncated todo panel |
| `Ctrl+S` | Steer — inject the queued items and the draft into the running turn |
| `Ctrl+B` | Background a running `!` shell command |
| `Ctrl+N` / `Ctrl+P` | Focus the `NotifyUser` updates panel / page forward (`Ctrl+N`) or back (`Ctrl+P`); pages hold at most 8 rows |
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
arguments, shows plugin commands as `<plugin>:<command>` and skill commands as `skill:<name>`, and
accepts with `Tab` or `Enter` (Enter also submits).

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
| `/restore [turn] [--force]` | Without arguments: restore selector (turns, changed files, `[y/N]` confirm). With a turn/`--force`: restore directly (requires `[experimental] file_restore`) |
| `/settings`, `/config` | Settings overview with `Config` and `Preferences` (`tui.toml`) tabs |
| `/experiments`, `/experimental` | Toggle `[experimental]` flags (`memory`, `file_restore`) |
| `/editor [command]` | Edit the current draft in an external editor, or open the Editor page |
| `/secondary-model`, `/subagent-model` | Show / list / set / clear `[secondary_model] default_model` (`list`, `<alias>`, `clear`) |
| `/reload`, `/reload-tui` | Re-read `config.toml` + `mcp.json` + `tui.toml`, or just `tui.toml` and theme |
| `/init` | Generate `AGENTS.md` through an agent turn |
| `/export-md`, `/export [path]` | Export the current session transcript as Markdown |
| `/export-debug-zip [path]` | Export a redacted debug ZIP archive |
| `/copy [last\|all]` | Copy the last (or all) assistant responses via OSC 52 |
| `/web [--no-open]` | Open the web UI of a running `omnicode web` daemon |
| `/connectors` | Read-only status of the managed account, providers, MCP servers and plugins |
| `/feedback`, `/bug [message]` | Show the issue tracker URL or save a feedback draft under `<home>/feedback/` |
| `/remote-control`, `/rc`, `/desktop`, `/install-desktop` | Planned Wave 4 features (report unavailable) |
| `/mcp-config`, `/update-config`, `/check-omnicode-docs`, `/import-from-cc-codex`, `/sub-skill[.review\|.consolidate]` | Built-in skill commands (activated as skills; `/skill:custom-theme` activates the built-in theme skill) |
| `/custom-theme [edit\|reset]` | Create/load the custom theme file (`<home>/themes/custom.toml`), edit it in the external editor or reset it to the template |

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

### Settings and experiments

`/settings` opens two tabs: `Config` (model, effort, permission/plan mode, theme, secondary model,
extra workspace dirs, experimental flags, provider and MCP counts) and `Preferences` (`tui.toml`
theme, editor, notifications, auto-update and path). `Tab`/`←`/`→` switch tabs, `↑↓`/`j/k` move,
`r` reloads `tui.toml`, `Esc`/`q` closes.

`/experiments` lists `Memory` and `File restore` with their resolved state (and an `(env: …)`
marker when an environment override is set). `Space` or `Enter` toggles the flag, writes
`[experimental]` to `config.toml`, and reports `<label> enabled` / `<label> disabled`.

### Editor, connector and restore pages

- `/editor` (no arguments) opens the Editor page showing the resolved editor (`/editor <command>`
  override > `tui.toml` `editor` > `$VISUAL` > `$EDITOR`) and the draft; `Enter`/`e` runs the
  editor on a temporary file and replaces the draft with the result.
- `/connectors` lists the managed account, configured providers (with key readiness), MCP
  servers and installed plugins; `↑↓`/`j/k` move, `Esc`/`q` closes.
- `/restore` (with `[experimental] file_restore = true` and no turn argument) lists recorded
  turns and their changed files (`+` added, `~` modified, `-` deleted). `Enter` asks
  `Restore turn N (M files)? [y/N]`; `y` restores the turn and records `file_restored`.

### Skills commands

The TUI catalog contains the built-in skills (`mcp-config`, `custom-theme`, `update-config`,
`check-omnicode-docs`, `import-from-cc-codex`, `sub-skill` with `sub-skill.review` and
`sub-skill.consolidate`) plus discovered user/project/plugin/extra skills. Activate a skill
with `/skill:<name> [args]`, plain shorthand `/<name> [args]` when it is not a built-in command,
or dotted `<parent>.<sub>` (exact dotted skill, built-in sub-skill variant, or `<sub>` as the
first argument of the parent skill). Activation shows the `▶ Activated skill: <name>` card,
records a durable `skill_activated` event, and sends the skill block to the model as a hidden
prompt (no `❯` user line); when a turn is running the activation is queued as a hidden prompt
and can be steered with `Ctrl+S`.

### Updates panel (NotifyUser)

The `NotifyUser` updates panel groups updates per agent channel into pages of at most 8 rows.
Unfocused it follows the latest page as new updates arrive; `Ctrl+N` focuses, `Ctrl+P`/`Ctrl+N`
page back/forward, `←`/`→` switch channels, `↑`/`↓` page, and `Esc` blurs. While focused, the
current page stays put as new updates append.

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

### Help pager

`/help` scrolls with `↑/↓`, `PgUp`/`PgDn` (10 rows), `Home`/`End` or `g`/`G`; `Esc`, `Enter` or
`q` closes it.

### Input editing and undo

`Shift+Enter` and `Ctrl-J` insert newlines; `Ctrl--` walks back through draft/cursor snapshots
(typing, paste, deletes, clears, completion accepts, editor results). `Esc` clears a non-empty
draft; pressing `Esc` twice on idle empty input opens the undo selector, where `↑↓` choose a
prompt to undo together with later turns and `Enter` applies it. `Ctrl-C` twice exits, and
`Ctrl-D` on an empty draft requires a second press within two seconds.

## Themes and `tui.toml`

Preferences live in `<home>/tui.toml`:

```toml
theme = "dark"          # dark | light | custom
editor = "nano --wait"  # /editor override > this > $VISUAL > $EDITOR
notifications = true    # terminal bell at turn completion
auto_update = true      # reserved for the updater
```

`theme` is applied at startup; `/theme [dark|light|custom]` switches and persists it. `/reload`
and `/reload-tui` re-read `tui.toml` (and config/MCP for `/reload`) and apply the theme.
`notifications = true` rings the terminal bell when a turn finishes.

`/custom-theme` creates or loads `<home>/themes/custom.toml` and selects the custom theme;
`/custom-theme edit` edits the file in the external editor and reloads it; `/custom-theme reset`
restores the dark-palette template. The file uses semantic tokens (`#RRGGBB` or `#RGB`), with
omitted tokens falling back to the dark palette:

```toml
primary = "#f9d06a"
accent = "#e8a857"
text = "#e0e0e0"
text_strong = "#f5f5f5"
text_dim = "#888888"
text_muted = "#6b6b6b"
border = "#b8934e"
border_focus = "#f97316"
success = "#4ec87e"
warning = "#f97316"
error = "#e85454"
shell_mode = "#bd93f9"
role_user = "#ffa53d"
```
