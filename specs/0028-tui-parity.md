# 0028 — TUI parity (0028a: slash commands + pages; 0028b: keybindings, tui.toml, themes)

Status: **0028a and 0028b implemented 2027-01-01** (`crates/tui` command surface, pages,
keybindings, `tui.toml` preferences, custom themes and PTY capture tests).

Behavior reference: `.tmp/plan/archive/17-cli-tui.md` Part B (behavior only; nothing ported).

## Requirements

### 0028a — Slash commands and pages

- R1. Slash command table (`commands.rs`, `COMMANDS`): 56 commands with unique names and aliases,
  non-empty descriptions. Existing commands gain documented aliases (`tasks`/`task`); new
  commands: `settings`/`config`, `experiments`/`experimental`, `editor`, `secondary-model`/
  `subagent-model`, `reload`, `reload-tui`, `init`, `export-md`/`export`, `export-debug-zip`,
  `copy`, `web`, `remote-control`/`rc`, `desktop`/`install-desktop`, `connectors`, `feedback`/
  `bug`; built-in skill commands `mcp-config`, `custom-theme`, `update-config`,
  `check-omnicode-docs`, `import-from-cc-codex`, `sub-skill`. The `/` popup lists all commands
  (and dynamic plugin/skill rows) with updated `(n/56)` scroll counts.
- R2. `/settings` / `/config` (`pages/settings.rs`): takeover page with `Config` and
  `Preferences` tabs (`Tab`/`←`/`→`/`Shift-Tab` switch, `↑↓`/`j/k` move, `r` re-reads
  `tui.toml`, `Esc`/`q` closes). Config rows show model, thinking effort, permission mode,
  plan mode, theme, secondary model default, extra workspace dirs, experimental memory/file
  restore, provider count and MCP server count; Preferences rows show `tui.toml` theme, editor
  (`$VISUAL / $EDITOR` when unset), notifications, auto-update and file path.
- R3. `/experiments` / `/experimental` (`pages/experiments.rs`): rows `Memory` and
  `File restore` with resolved on/off state, `(env: …)` marker when
  `OMNICODE_EXPERIMENTAL_MEMORY` / `OMNICODE_EXPERIMENTAL_FILE_RESTORE` is set, `Space`/`Enter`
  toggles the corresponding `[experimental]` field, persists `config.toml` through
  `AppState::save_config`, shows `<Label> enabled|disabled`, and refreshes; `↑↓`/`j/k`, `Esc`/`q`.
- R4. `/editor [command]` (`editor_launch.rs`, `pages/editor.rs`): with an argument, runs the
  editor command on the current draft in a temporary file (filename passed via
  `OMNICODE_EDITOR_FILE`, launched with `sh -c '<editor> "$OMNICODE_EDITOR_FILE"'`; `cmd /C` on
  Windows), replaces the draft and reports `Edited input in <command>.`; without arguments opens
  the Editor page showing the resolved editor (`/editor` override > `tui.toml` editor > `$VISUAL`
  > `$EDITOR`), the draft preview and `Enter`/`e` to edit. `PageAction::EditorText` closes the
  page and stores the edited draft; missing editor and non-zero editor exits report errors
  (`No editor configured. …` / `Editor failed: …`).
- R5. `/secondary-model` / `/subagent-model` (`config_cmds.rs`): no arguments prints
  `Secondary model: <alias|not set>` and available aliases; `list` prints
  `alias: provider/model (effort …) ← default` rows (or the empty hint); `<alias>` sets
  `[secondary_model] default_model` when the alias exists and persists `config.toml`; `clear`
  removes the default; unknown aliases error with `Unknown secondary model: <x>. Configured: …`.
- R6. `/reload` re-reads `config.toml`, `mcp.json` and `tui.toml`, updates model alias, effort,
  permission/plan mode, servers, context window and theme, then reports
  `Reloaded configuration.` (parse errors report `Reload failed: …` and keep the old state).
  `/reload-tui` re-reads `tui.toml`, applies the theme (`dark`/`light`) and reports
  `Reloaded TUI preferences (theme: <name>).`; invalid theme errors.
- R7. `/init`: when `<workspace>/AGENTS.md` exists reports `AGENTS.md already exists.`;
  otherwise reports `Generating AGENTS.md...` and submits the built-in `INIT_PROMPT` as a user
  prompt (`init_export.rs` constant `INIT_PROMPT`).
- R8. `/export-md [path]` / `/export` (`export_cmds.rs`): requires an active session
  (`No active session to export.`); renders the main-agent wire log as Markdown
  (`# <title>`, `- Session: <id>`, `- Exported: <ms> ms`, `## User` / `## Assistant` sections
  skipping hidden prompts, empty text and non-message events); default output
  `<workspace>/omnicode-<id8>.md`, relative paths resolve against the workspace and parent
  directories are created; reports `Exported Markdown to <path>`.
- R9. `/export-debug-zip [path]`: requires an active session; calls
  `export_debug_zip` with blobs and the global log enabled; default output
  `<workspace>/omnicode-debug-<id8>-<ts>.zip`; reports `Exported debug ZIP to <path>` or
  `Export failed: …`.
- R10. `/copy [last|all]`: collects assistant messages from the transcript (falling back to
  `assistant_message` wire events when the transcript has none); `last` copies the latest,
  `all` joins all with blank lines; emits the OSC 52 clipboard sequence
  (`ESC ] 52 ; c ; <base64> BEL`, exposed as `osc52_copy_sequence`) when stdout is a
  terminal and reports `Copied to clipboard.`; empty content reports `Nothing to copy.`.
- R11. `/web [--no-open]`: reads `<home>/daemon.pid` (`{"http":…}`) and `<home>/daemon.token`
  to build `<http>` or `<http>/#token=<token>`; when no daemon info exists reports
  `The web daemon is not running. Start it with \`omnicode web\`.`. `--no-open` or
  `OMNICODE_NO_BROWSER=1` reports `Web UI: <url>` without launching a browser; otherwise opens
  the platform browser (`open` / `cmd /C start` / `xdg-open`) and reports
  `Opened web UI in browser: <url>` or a browser error with the URL.
- R12. Planned-feature and status commands: `/remote-control` / `/rc` errors with
  `Remote control is not available in this build yet: remote-control tunnel is planned for
  W4-12.`; `/desktop` / `/install-desktop` errors with `The desktop app is not available in this
  build yet: native desktop app is planned for W4-01.`. `/connectors` (`pages/connectors.rs`)
  lists the managed account (region/base URL, `connected` or `not signed in`), configured
  providers (`ready` when a credential or `api_key_env`/`api_key_envs` exists, else
  `missing key`), MCP servers (`enabled`/`disabled` with transport/target) and installed plugins
  (`enabled`/`disabled` with version/source); keys `↑↓`/`j/k`, `Esc`/`q`. `/feedback` / `/bug`
  with no message prints the issue tracker URL (`https://github.com/Hilbras/OmniCode/issues`);
  with a message writes `<home>/feedback/feedback-<ms>.md` containing the message, version,
  session id, workspace and OS and reports `Saved feedback draft to <path>. …`.
- R13. Built-in skills (`builtin_skills.rs`) are real `Skill` entries (`source = Builtin`,
  `trust = Trusted`, path `builtin/<name>.md`) merged into the TUI catalog with discovered
  external skills (built-ins first so user/project skills override same names):
  `mcp-config`, `custom-theme`, `update-config`, `check-omnicode-docs`, `import-from-cc-codex`,
  and `sub-skill` with dotted variants `sub-skill.review` and `sub-skill.consolidate`.
  `/skills` lists built-ins and variants; `/mcp-config`, `/custom-theme`, `/update-config`,
  `/check-omnicode-docs`, `/import-from-cc-codex` and `/sub-skill [review|consolidate] [args]`
  activate the corresponding skill.
- R14. Dynamic skill dispatch (`skill_runtime.rs`, `slash.rs`): `/skill:<name> [args]`
  activates an external or built-in skill (`User activated the skill "<name>". Follow the loaded
  skill instructions.` block with `<skill-content name source trust>` and optional
  `Arguments: …`); shorthand `/<name> [args]` falls back to a skill when no built-in/alias or
  plugin command matches; dotted `<parent>.<sub>` resolves an exact dotted skill first, then a
  built-in sub-skill variant, then the parent skill with `<sub>` prefixed to the arguments.
  Activation records a durable `skill_activated` event (`trigger: "user-slash"`, name, args,
  path, source, trust, tool grants) through `SessionHandle::append_event`, adds the old
  `▶ Activated skill: <name>` transcript card with args preview, and sends the rendered block as
  a hidden model-facing prompt (no `❯` user line; when busy it is queued as a hidden prompt
  (`QueuedMessage.hidden`) and steered by `Ctrl+S`). Unknown explicit skills report
  `Unknown skill: <name>`; `/skill:` without a name reports `Usage: /skill:<name> [args]`;
  unknown shorthand keeps `Unknown command: /<name>. Type /help for commands.`.
  Slash completions include external skills as `skill:<name>` rows (accept → `/skill:<name> `).
- R15. Updates/NotifyUser panel (`notify_panel.rs`, `notify_panel_render.rs`): each update is
  split into pages of at most 8 source rows (`MAX_PAGE_ROWS = 8`); `total_pages()` counts
  pages of the active channel; `Ctrl-P` focuses and pages back, `Ctrl-N` focuses when unfocused
  and pages forward when focused; focused `↑`/`↓` page; pages stay stable when new updates
  append while focused; unfocused panels auto-follow the latest page; rendered body rows are
  capped at 8 and the title shows `<page>/<total>`.
- R16. `/restore` selector (`pages/restore.rs`, `history_cmds.rs`): with `file_restore` enabled
  and no explicit turn/force argument, `/restore` opens a takeover page listing recorded turns
  and (for the selected turn) changed files with `+` added / `~` modified / `-` deleted;
  `↑↓`/`j/k` select, `Enter` arms `Restore turn <N> (<M> file[s])? [y/N]`, `y` returns
  `PageAction::RestoreTurn` (restores via `SessionHandle::restore_files`, records
  `file_restored`, closes the page and prints the report), `n`/`Esc` cancels the confirm, `Esc`
  closes the page. No session or no recorded turns reports `No recorded turns to restore.`;
  disabled flag keeps `Restore is disabled. …`; explicit `/restore <turn> [--force]` keeps the
  direct restore path.
- R17. No legacy names; all new modules stay under the 400-line guard; errors stay typed or
  transcript errors (no panics on IO paths).

## Tests

- `crates/tui/tests/commands_extra.rs`: command table (56 entries, unique names/aliases,
  aliases, built-in names and dotted variants); `/settings` + `/experiments` render, tab
  switch, `tui.toml` reload and toggling persisted to `config.toml`; `/secondary-model` /
  `/subagent-model` list/set/clear/unknown + `/reload` + `/reload-tui`; `/editor` command and
  page round-trip with a fake editor script; `/connectors` rows, `/feedback` draft, `/web
  --no-open` daemon detection, `/remote-control`, `/desktop` stubs.
- `crates/tui/tests/export_cmds.rs`: `/init` prompt and existing file, `/export-md` default and
  explicit paths with Markdown content, `/export-debug-zip` archive creation, `/copy` messages.
- `crates/tui/tests/skill_dynamic.rs`: `/skill:demo` activation card/durable record/hidden
  prompt; shorthand, exact dotted and parent-fallback dispatch; built-in commands/variants,
  `/skills` listing and unknown errors; dynamic `skill:` completion; busy hidden queue item.
- `crates/tui/tests/pages_extra.rs`: settings/experiments/connectors navigation and close keys;
  editor page failing-editor error.
- `crates/tui/tests/restore.rs`: restore selector list/files/confirm cancel/confirm restore
  (`file_restored`), empty state, disabled gate.
- `crates/tui/tests/updates_panel.rs`: 8-row page cap, Ctrl-P/N paging, stable focused page on
  append, unfocused latest-page follow, App key routing.
- Existing `crates/tui/tests/slash.rs` updated for the 56-command popup counts.

### 0028b — Keybindings, `tui.toml`, themes, PTY tests

- R18. Keybindings (`keys.rs`, `input_keys.rs`, `draft_undo.rs`, `keybindings.rs`):
  - `Shift-Enter` and `Ctrl-J` insert a newline without submitting (`from_crossterm` maps
    Shift+Enter to `KeyCode::Newline`; Enter with `shift` and Ctrl-J are also accepted);
  - `Ctrl-G` opens the external editor on the current draft using the resolved editor
    (`/editor` override > `tui.toml` `editor` > `$VISUAL` > `$EDITOR`); in tests/headless App
    it runs synchronously via `editor_launch::edit_text` (temp file in `OMNICODE_EDITOR_FILE`),
    while the real terminal loop (`terminal_active`) defers through `pending_editor`,
    disables mouse capture, restores the terminal, runs the editor, re-initialises ratatui
    and redraws; results replace the draft with an undo snapshot and report
    `Updated input from editor.` (errors report `No editor configured. …` / `Editor failed: …`);
  - `Ctrl--` restores the previous draft/cursor snapshot (up to 100 snapshots pushed before
    typing, newline, paste, backspace/delete, Ctrl-C/Esc clear, completion accept, editor
    results and command edits; Enter clears the undo stack);
  - `Esc Esc` while idle with an empty draft (second Escape within 1.5 s; any non-Escape key
    resets the timer) opens the undo selector (`pages/undo_selector.rs`), listing undoable
    user prompts since the last undo/compaction with `↑↓`/`j/k`, `Enter` → `PageAction::UndoPrompt`
    (undoes the selected prompt and later turns via `handle_undo_command`), `Esc`/`q` close;
    no undoable prompts report `Nothing to undo.`;
  - `Ctrl-D` on an empty draft, no page and no approval requires a second press within 2 s
    (message `Press Ctrl+D again to exit`; transient footer hint mirrors it), sharing the
    double-press timer with `Ctrl-C` (`Press Ctrl+C again to exit`);
  - existing `Ctrl-B` background shell, `Ctrl-P`/`Ctrl-N` Updates paging (8-row pages),
    `Ctrl-E` approval preview and `Ctrl-S` steering remain and are documented;
  - the `/help` page renders `keybindings::SHORTCUTS` (single table pinned by tests) and its
    pager supports `↑↓`, `PgUp`/`PgDn` (10 rows), `Home`/`End`, `g`/`G`, `Esc`/`Enter`/`q`.
- R19. `tui.toml` preferences (`tui_prefs.rs`): `<home>/tui.toml` with optional `theme`
  (`dark|light|custom`), `editor`, `notifications` (default on) and `auto_update` (default on,
  reserved for the W4 updater); unknown fields fail parsing; `save` writes `0600` temp + rename.
  `App::new` applies the configured theme at startup; `/theme [dark|light|custom]` switches
  and persists `theme` (no argument toggles dark/light; unknown names error);
  `/reload` and `/reload-tui` re-read `tui.toml` and apply the theme (`custom` loads the custom
  palette); `notifications = true` rings the terminal bell at turn completion when
  `terminal_active` and stdout is a terminal; Settings shows all four preferences.
- R20. Custom theme (`custom_theme.rs`): `<home>/themes/custom.toml` with the semantic palette
  tokens `primary`, `accent`, `text`, `text_strong`, `text_dim`, `text_muted`, `border`,
  `border_focus`, `success`, `warning`, `error`, `shell_mode`, `role_user`, each a `#RRGGBB`
  or `#RGB` color; omitted tokens fall back to the dark palette; unknown fields or invalid
  colors are typed errors; `TEMPLATE` is the starter file matching the dark palette.
  `/custom-theme` creates the template when missing, loads it and selects `theme = "custom"`
  (persisted); `edit` opens the resolved editor on the file, writes the result back and
  reloads it; `reset` rewrites the template; `/theme custom` without the file reports
  `No custom theme found at …`; the built-in `custom-theme` skill remains activatable via
  `/skill:custom-theme`.
- R21. Tests:
  - `crates/tui/tests/keys_extra.rs` (6): shortcut table + help pager (`End`/`Home`/`G`/`g`),
    newline shortcuts and Ctrl-- draft/paste undo, Ctrl-G via fake `$EDITOR` round-trip and
    missing-editor error, `Esc Esc` undo selector loading/undoing a seeded prompt and
    empty-state notice, double-press Ctrl-D and non-empty draft behaviour.
  - `crates/tui/tests/themes.rs` (4): `tui.toml` load/default/save/unknown-field; startup theme
    and `/theme` persistence/toggle/error; custom theme template/partial overrides/invalid
    colors/`/custom-theme edit|reset`/`/reload-tui`; parser and editor resolution priority.
  - `apps/cli/tests/tui_pty.rs` (1): real PTY capture of the `omnicode` binary — trust gate,
    welcome/model/context layout, Ctrl-G suspends/restores the terminal and inserts edited
    text, Ctrl-J newline keeps both draft lines without creating a session, `/exit` exits 0.
  - Existing `updates_panel.rs` pins Ctrl-P/N 8-row paging; `approval.rs` pins Ctrl-E;
    `tasks_page.rs` pins Ctrl-B; `pages.rs` help pager updated for the longer shortcut list.
- R22. Sizes stay under the 400-line guard (`app.rs` key handling split into `input_keys.rs`,
  `draft_undo.rs`, `keybindings.rs`, `custom_theme.rs`, `pages/undo_selector.rs`); no legacy
  names; docs/guides/tui.md, docs/reference/slash-commands.md and docs/reference/environment.md
  document shortcuts, `tui.toml`, `themes/custom.toml` and `OMNICODE_EDITOR_FILE`.
