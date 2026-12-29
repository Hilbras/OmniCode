---
title: Slash commands
description: Every slash command available in the terminal UI.
---

# Slash commands

Type `/` in the TUI editor to open live completion. The table lists all 33 commands.

| Command | Aliases | Description | Arguments |
| --- | --- | --- | --- |
| `/help` | `/h`, `/?` | Show available commands and shortcuts | |
| `/yolo` | `/yes` | Never Ask mode | |
| `/auto` | | Ask When Needed mode | |
| `/permission` | | Select permission mode | |
| `/model` | | Switch LLM model | |
| `/effort` | `/thinking` | Switch thinking effort | `[low\|medium\|high]` |
| `/provider` | `/providers` | Manage AI providers (add / delete / refresh) | |
| `/skills` | | Browse available skills | |
| `/tasks` | | Browse background tasks, inspect output and stop them | |
| `/subagents` | | Browse available subagent profiles | |
| `/mcp` | | Manage MCP servers: add, edit, test and remove them | |
| `/tools` | `/tool` | List builtin tools | |
| `/sessions` | `/resume` | Browse and resume sessions | |
| `/title` | `/rename` | Set or show session title | `<title>` |
| `/fork` | | Fork the current session into a copy without switching to it | |
| `/plan` | | Toggle plan mode | `[on\|off\|clear]` |
| `/swarm` | | Toggle swarm mode or run one task in swarm mode | `[on\|off] \| <task>` |
| `/tower` | | Report tower status, toggle tower mode, or turn it on with a base branch | `[status\|teardown\|on\|off] \| <base-branch>` |
| `/context` | | Set how much context a model may fill | `[200k\|1M\|reset]` |
| `/status` | | Show current session and runtime status | |
| `/new` | `/clear` | Start a fresh session | |
| `/theme` | | Set the terminal UI theme | `[dark\|light]` |
| `/exit` | `/quit` | Exit the application | |
| `/version` | | Show version information | |
| `/goal` | | Start or manage an autonomous goal | `[status\|pause\|resume\|cancel\|replace\|next] \| <objective>` |
| `/usage` | | Show session tokens + context window + plan quotas | |
| `/compact` | | Compact the conversation (`here [N]`, focus, `--preview`, `--aggressive`) | `[here [N]] [--preview] [--aggressive] [focus]` |
| `/undo` | | Withdraw the last prompt from the transcript | |
| `/btw` | | Ask a forked side agent a question | |
| `/memory` | | Review, confirm and forget the memories saved for this project | `[list [scope] [status]] \| show <id> \| confirm <id> \| forget <id> [reason] \| export [path] \| pending \| approve [id]` |
| `/plugins` | | Manage installed plugins: list, install, enable, disable, remove | `[list] \| install <path> \| info <id> \| enable <id> \| disable <id> \| remove <id> \| reload` |
| `/restore` | | Restore files from a previous turn (requires `[experimental] file_restore`) | `[turn] [--force]` |
| `/add-dir` | | Add or list additional workspace directories remembered per project | `[path] \| list` |

## Page keys

Open pages respond to `Esc`/`q` to close and `↑/↓` (or `j/k`) to move. Page-specific keys:

- `/tasks` — `Tab` filter, `Enter`/`o` detail, `s` stop confirm, activity viewer `g/G`, `Ctrl+O`.
- `/memory` — `Enter` detail, `c` confirm, `f` forget, `r` refresh.
- `/plugins` — `Space` toggle, `u` update, `d` remove confirm, `r` reload.
- Approval panel — `1–4`, `Enter`, `Ctrl+E` preview.
