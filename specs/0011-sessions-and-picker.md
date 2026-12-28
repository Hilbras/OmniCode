# Sessions + `/sessions` picker

Status: implemented 2026-12-23 (`crates/protocol/src/session.rs`,
`crates/kernel/src/index.rs`, `crates/session/src/{lib,meta,meta_ops,meta_sanitize}.rs`,
`crates/sdk/src/{harness,session,wire,channel}.rs`, `crates/tui/src/session_ops.rs`,
`crates/tui/src/pages/sessions*.rs`, `crates/tui/src/{slash,commands,app,app_helpers,lib}.rs`,
`apps/cli/src/{main,tui_launch}.rs`).

## Session metadata (`SessionMeta`)

- S1. New fields (all serde-defaulted for old `session.json` files):
  `work_dir` (old `workDir`), `last_prompt` (old `lastPrompt`), `custom_title`
  (old `titleKind: custom`).
- S2. `SessionStore::create_in(title, work_dir)` records the workspace directory and writes
  `session_created {title, work_dir}`; `create(title)` wraps it with `""`.
- S3. Every `append_event` touches `updated_at` (session.json + SQLite index). A
  `prompt_submitted` event also runs `apply_prompt_metadata` (old
  `applyPromptMetadataUpdate`): `last_prompt` is sanitized (PEM blocks, `Authorization:
  Bearer …`, `api_key=`/`token:`/`secret=`/`password=` key/value pairs, `sk-…` tokens →
  `[redacted]`; control chars/whitespace collapsed; max 4000 chars) and, while the title
  is still untitled (`""`, `New Session`, `New session`) and not custom, replaced by the
  prompt text (max 200 chars).
- S4. `/title <text>` (`SessionStore::set_custom_title`) truncates to 200 chars, marks
  `custom_title = true` (auto-title never overwrites it) and appends `session_renamed`.
  `rename()` also marks the title custom. Forks copy `work_dir`/`last_prompt` and get a
  custom `"<title> (fork)"`; imports preserve the new fields.
- S5. SQLite `sessions` table gains `work_dir`, `last_prompt`, `custom_title`; opening an
  older database runs `ALTER TABLE` for missing columns. `Index::delete_session` removes
  the session row plus its events (and FTS rows). `SessionStore::delete(id)` removes the
  session directory and index rows, returning a typed not-found error for unknown ids.
- S6. SDK: `Harness::create_session_in(title, work_dir)` and `Harness::delete_session(id)`;
  `SessionHandle::delete()`. JSON-RPC: `session.create` accepts `work_dir` (default title
  `New Session`); new method `session.delete {id}`.

## TUI `/sessions` picker (`pages/sessions*.rs`)

- P1. `/sessions` (alias `/resume`) opens a full-screen takeover on the current workspace
  scope. Rows come from the store, most recently updated first.
- P2. Layout (old `SessionPickerComponent`): top rule, title `Sessions` / `All sessions`
  with `  (type to search)` when the query is empty, hint line
  `↑↓ navigate · Ctrl+A all|current cwd · Ctrl+X delete · Enter select · Esc cancel`
  (`Backspace clear` prefix while searching), optional `Search: <query>` row.
- P3. Session card: `❯ ` pointer + title (selected bold primary, else text; empty title
  falls back to the id) + inline relative time (`just now`, `5m ago`, `3h ago`, `2d ago`)
  + green `← current`; second line `  <full id>   <dir>` (`~`-aliased home; wraps to its
  own line with left-truncated `…/tail` dir when too wide); optional third line
  `  › <last prompt>` (single-lined, truncated).
- P4. Keys: `↑↓` move, `PgUp/PgDn` page by the visible window, typed printable chars
  append to the fuzzy query (matches title/id, best scores first), `Backspace` deletes a
  query char, `Esc` clears a non-empty query else closes, `Enter` resumes the selected
  session, `Ctrl+A` toggles cwd/all scope and clears the query, `Ctrl+X` arms an inline
  delete confirmation for the selected row (`Delete session "<title>"? [y/N]`; `y`/`Y`
  shows `Deleting session "<title>"…` and deletes, `n`/`N`/`Esc` cancels; other keys are
  swallowed while armed).
- P5. Footer `Showing a-b of N sessions` (or `N loaded / M sessions` in cwd scope, or
  `N matches` while searching) when rows overflow the 4-card visible window or a query is
  active. Empty scope: `No sessions found.`; no query match: `No matches`.
- P6. Delete: deleting a non-current session updates the picker rows in place and appends
  `Session deleted.`; deleting the current session clears the transcript/session id,
  closes the picker and appends `Session deleted.`; failures keep the row, append
  `Failed to delete session <id>: <reason>`. `Esc`/`Ctrl+C`/`Ctrl+D` while the picker is
  open navigate as usual (Ctrl+C cancels a turn/exit as before).

## Resume, replay, `/title`, `/fork`, startup flags

- R1. Selecting a session (or `--resume <id>` / `--continue`) clears the transcript,
  switches `state.session_id`, replays durable events into transcript items (user
  prompts, thinking blocks, assistant replies, tool cards paired by call id with output
  and error status) and restores context tokens (last step usage) and plan mode (last
  `note {plan_mode}`). It appends `Resumed session (<id>).`
- R2. The selected session must belong to the current working directory (or have an empty
  `work_dir`). For another directory the picker closes and prints
  `Current session is in a different working directory.` plus
  `  To resume, run: cd <dir> && omnicode --resume <id>` (shell-quoted). Selecting the
  already-current session shows `Already on this session.` Switching while a turn is
  active shows `Cannot switch sessions while streaming — press Esc or Ctrl-C first.`
  (and `/sessions` does not open).
- R3. `/new`/`/clear` clears the transcript, session id and context tokens
  (`Started a fresh session.`); the next prompt lazily creates a session with title
  `New Session` and the current work dir.
- R4. `/title [text]` (alias `/rename`) shows `Session title: <title>` or
  `Session title: (not set) — id: <id>` when empty, lazily creates a session when setting,
  and appends `Session title set to: <text>` (errors `Failed to set title: <msg>`).
- R5. `/fork` keeps the current session, forks it, and appends
  `Session forked (<id>). Still in the original session; switch to the fork via /sessions.`
  plus the resume command (`To enter the fork in a new process, run: cd … && omnicode
  --resume <fork-id>`). No active session → `No active session. Send a message to start one.`
- R6. CLI top-level flags: `--resume [<id>]` (`-r`, alias `--session`, short alias `-S`;
  bare value opens the picker), `--continue` (`-c`; resumes the newest session for the
  workspace or prints `No sessions to continue under "<dir>"; starting a fresh session.`).
  Both are applied once the trust gate closes; tests can set
  `App.startup_resume`/`App.startup_continue`.

## Tests

- `crates/session/tests/metadata.rs` (5): work dir + auto-title + last prompt, custom-title
  protection, secret redaction + caps, updated-at touch + fork + delete, legacy index
  migration.
- `crates/tui/tests/sessions.rs` (5): picker cards/search/scope/delete confirm + delete,
  resume with replay, `/title` + `/fork`, startup `--continue`/`--resume`/bare picker,
  other-work-dir resume command.
- PTY verified: picker card layout with `← current` + `› last prompt`, multi-session
  resume replay (`❯ first session prompt`, `Resumed session (…)`), `Ctrl+A` all-sessions,
  `Ctrl+X` + `y` delete, bare `--resume` picker, `--continue` resume.
