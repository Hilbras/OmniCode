---
title: Slash commands
description: Every slash command available in the terminal UI.
---

# Slash commands

Type `/` in the TUI editor to open live completion. The table lists all 56 commands; dynamic
plugin commands (`<plugin>:<command>`) and external skills (`skill:<name>`) appear in the popup
when available.

| Command | Aliases | Description | Arguments |
| --- | --- | --- | --- |
| `/help` | `/h`, `/?` | Show available commands and shortcuts | |
| `/yolo` | `/yes` | Never Ask mode | |
| `/auto` | | Ask When Needed mode | |
| `/permission` | | Select permission mode | |
| `/model` | | Switch LLM model | |
| `/effort` | `/thinking` | Switch thinking effort | `[low\|medium\|high]` |
| `/provider` | `/providers` | Manage AI providers (add / delete / refresh) | |
| `/skills` | | Browse available skills (built-ins + discovered) | |
| `/tasks` | `/task` | Browse background tasks, inspect output and stop them | |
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
| `/theme` | | Set the terminal UI theme (persists to `tui.toml`) | `[dark\|light\|custom]` |
| `/exit` | `/quit` | Exit the application | |
| `/version` | | Show version information | |
| `/goal` | | Start or manage an autonomous goal | `[status\|pause\|resume\|cancel\|replace\|next] \| <objective>` |
| `/usage` | | Show session tokens + context window + plan quotas | |
| `/compact` | | Compact the conversation context | `[here [N]] [--preview] [--aggressive] [focus]` |
| `/undo` | | Withdraw the last prompt from the transcript | |
| `/btw` | | Ask a forked side agent a question | |
| `/memory` | | Review, confirm and forget the memories saved for this project | `[list [scope] [status]] \| show <id> \| confirm <id> \| forget <id> [reason] \| export [path] \| pending \| approve [id]` |
| `/plugins` | | Manage installed plugins: list, install, enable, disable, remove | `[list] \| install <path> \| info <id> \| enable <id> \| disable <id> \| remove <id> \| reload` |
| `/restore` | | Restore files from a previous turn: no arguments opens the turn selector, with a turn restores directly (requires `experimental.file_restore`) | `[turn] [--force]` |
| `/add-dir` | | Add or list additional workspace directories remembered per project | `[path] \| list` |
| `/login` | | Sign in to the managed OmniCode account (device flow) | `[mainland-cn\|global]` |
| `/logout` | `/disconnect` | Sign out of the managed OmniCode account | |
| `/settings` | `/config` | Open settings: configuration and terminal UI preferences (`tui.toml`) | |
| `/experiments` | `/experimental` | Toggle experimental feature flags (`memory`, `file_restore`) | `[on\|off]` |
| `/editor` | | Open the external editor for the current input, or the Editor page | `[command]` |
| `/secondary-model` | `/subagent-model` | Show, list, set or clear the default subagent model | `[list\|alias\|clear]` |
| `/reload` | | Reload configuration, MCP servers, skills and plugins | |
| `/reload-tui` | | Reload terminal UI preferences and theme | |
| `/init` | | Generate an `AGENTS.md` file for this project | |
| `/export-md` | `/export` | Export the current session transcript as Markdown | `[path]` |
| `/export-debug-zip` | | Export a redacted debug ZIP archive | `[path]` |
| `/copy` | | Copy the last response to the clipboard (OSC 52) | `[last\|all]` |
| `/web` | | Open the web interface of a running `omnicode web` daemon | `[--no-open]` |
| `/remote-control` | `/rc` | Remote control tunnel (planned for Wave 4; reports unavailable) | |
| `/desktop` | `/install-desktop` | Native desktop app (planned for Wave 4; reports unavailable) | |
| `/connectors` | | Show configured connectors and connection status | |
| `/feedback` | `/bug` | Report a bug or send feedback (URL or saved draft) | `[message]` |
| `/mcp-config` | | Built-in skill: configure MCP servers for this project | |
| `/custom-theme` | | Create/load the custom theme file (`themes/custom.toml`), edit it in the external editor or reset the template (`/skill:custom-theme` still activates the built-in skill) | `[edit\|reset]` |
| `/update-config` | | Built-in skill: update OmniCode configuration | `[request]` |
| `/check-omnicode-docs` | | Built-in skill: check the OmniCode documentation for this project | |
| `/import-from-cc-codex` | | Built-in skill: import configuration from Claude Code or Codex | |
| `/sub-skill` | | Built-in skill: run a sub-skill; dotted variants `/sub-skill.review` and `/sub-skill.consolidate` dispatch directly | `[review\|consolidate] [args]` |

## Dynamic skills

- `/skill:<name> [args]` activates any discovered skill (built-in or user/project/plugin/extra).
- `/<name> [args]` is shorthand when no built-in command or alias matches.
- `<parent>.<sub>` resolves an exact dotted skill name first, then a built-in sub-skill variant
  (`sub-skill.review`, `sub-skill.consolidate`), then the parent skill with `<sub>` as the first
  argument.
- Activation shows the `▶ Activated skill: <name>` card, records `skill_activated` (trigger
  `user-slash`) and sends the rendered skill block as a hidden prompt; when busy it is queued as a
  hidden prompt and can be steered with `Ctrl+S`.

## Page keys

Open pages respond to `Esc`/`q` to close and `↑/↓` (or `j/k`) to move. Page-specific keys:

- `/tasks` — `Tab` filter, `Enter`/`o` detail, `s` stop confirm, activity viewer `g/G`, `Ctrl+O`.
- `/memory` — `Enter` detail, `c` confirm, `f` forget, `r` refresh.
- `/plugins` — `Space` toggle, `u` update, `d` remove confirm, `r` reload.
- `/settings` — `Tab`/`←`/`→` switch `Config`/`Preferences` tabs, `r` reload `tui.toml`.
- `/experiments` — `Space`/`Enter` toggles the selected flag.
- `/connectors` — `↑↓`/`j/k` navigate the connection rows.
- `/editor` — `Enter`/`e` edits the draft in the resolved external editor.
- `/restore` selector — `↑↓` select a turn, `Enter` arms `[y/N]`, `y` restores, `n`/`Esc`
  cancels the confirm.
- Undo selector (`Esc Esc` on idle empty input) — `↑↓`/`j/k` select a prompt, `Enter` undoes it
  with later turns, `Esc`/`q` closes.
- Updates panel — `Ctrl+N` focuses / pages forward, `Ctrl+P` pages back, `←`/`→` channel,
  `↑`/`↓` page, `Esc` blurs; pages hold at most 8 rows.
- Help pager (`/help`) — `↑↓`, `PgUp`/`PgDn` (10 rows), `Home`/`End`, `g`/`G`, `Esc`/`Enter`/`q`.
- Approval panel — `1–4`, `Enter`, `Ctrl+E` preview.
