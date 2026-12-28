# 0024 — External hooks & plugins

Status: **0024a–0024c implemented 2026-12-28/29** — hooks, plugins and `/plugins` TUI complete.
Behavior reference: old `packages/engine/src/features/externalHooks/` and
`docs/en/customization/hooks.md` (rewritten, not ported).

## Requirements

### 0024a — `crates/hooks`: config, matcher, runner, decisions + event wiring

- R1. Config (`crates/config/src/hooks.rs`): `[[hooks]]` array; each rule has
  exactly six fields: `event` (required, one of the 20 known names), `matcher`
  (optional regex string), `command` (required non-empty), `timeout` (optional
  1..=600 seconds, default 30), `cwd` (optional path; default session project
  dir), `env` (optional table, identifier keys `[A-Za-z_][A-Za-z0-9_]*`, at
  most 64 entries). Unknown fields, unknown events, out-of-range timeouts, bad
  env keys and empty commands fail config load (`deny_unknown_fields`).
  Layered merge: a non-empty project/global list replaces the layer below;
  managed tier wins wholesale.
- R2. Events (`crates/hooks/src/types.rs`): the 20 names
  `UserPromptSubmit, UserPromptQueued, PreToolUse, PostToolUse,
  PostToolUseFailure, Stop, StopFailure, Interrupt, TurnStarted,
  PermissionRequest, PermissionResult, SessionStart, SessionEnd,
  SessionHeartbeat, SubagentStart, SubagentStop, TaskStarted, Notification,
  PreCompact, PostCompact` with exact case-sensitive wire names. Every stdin
  payload is JSON with base keys `{hook_event_name, session_id, session_title,
  client_type, cwd}` (`client_type = "omnicode_code_cli"`) plus event fields in
  snake_case.
- R3. Matcher/selection (`crates/hooks/src/match.rs`): an empty or absent
  matcher matches all targets; otherwise the regex must match the event target
  (tool name, prompt text, source, reason, task kind, notification type, agent
  name, compact trigger). Invalid regexes never match and never crash. Matching
  hooks run in parallel; rules with identical `command` values run once
  (first match wins); rules keep declaration order in the result list.
- R4. Runner (`crates/hooks/src/run.rs`): spawn `/bin/sh -c <command>` (cmd /C
  on Windows) in its own process group with stdin = JSON payload; a minimal
  environment whitelist (`PATH, HOME, USER, TMPDIR, TMP, TEMP, SHELL, LANG,
  LC_ALL`) plus rule `env` (ambient secrets are not inherited by default).
  Timeout sends SIGTERM to the process group, waits 100 ms, then SIGKILL; a
  timed-out process yields allow with `timed_out = true`. Exit 0 = allow,
  exit 2 = block with trimmed stderr as reason, other non-zero = allow,
  crash/signal (no exit code) = allow with `errored = true` (fail-open);
  spawn failure (missing cwd/binary) also fails open with `errored = true`.
- R5. Stdout JSON decisions: on exit 0, stdout trimmed as JSON object may carry
  `message` and/or `hookSpecificOutput.permissionDecision`
  (`"approve" | "deny"`) with `permissionDecisionReason` (stringified scalars
  accepted); `deny` -> block, `approve` -> approve, anything else -> allow with
  the structured message. Empty object is structured output with no message;
  plain stdout is not structured and may serve as prompt/stop context.
- R6. Decision resolution: across all matching hooks, block wins over approve;
  an empty block reason uses the pinned default `Blocked by <Event> hook`;
  approve carries an optional reason. `hook_decision` protocol event
  (`EventKind::HookDecision`, `"hook_decision"`) records `{event, target,
  action, reason, matched, failed}` whenever at least one hook matched
  (failed = timed-out, errored or non-zero-exit-except-2 results).
- R7. Agent-loop wiring (`crates/agent/src/turn_hooks.rs`, `turn_admit.rs`,
  `turn_batch.rs`, `turn.rs`): static admission checks, permission policy and
  shell-policy denies run first (hard-deny/static deny cannot be overridden).
  `PreToolUse` runs before interactive approval; block refuses the call with
  the reason and fires `PostToolUseFailure`; approve turns an `ask` into
  allow without prompting (allow stays allow, deny stays deny). Interactive
  approvals fire `PermissionRequest` before waiting and `PermissionResult`
  after the decision (`decision` allow/allow_session/deny, `scope` session for
  allow_session). Executed calls fire `PostToolUse` on success and
  `PostToolUseFailure` on error (payload has `tool_name`, `tool_input`,
  `tool_call_id`, `tool_output` excerpt or `error {type, message}`). Missing
  tools and activation calls follow the same post-tool hooks. When the model
  would finish a turn with no tool calls, `Stop` runs (`stop_hook_active`);
  a block appends the reason as an injected reminder (`source = "stop_hook"`)
  and continues the turn, capped at 8 continuations per turn; allowed Stop
  stdout context is not appended. `PreToolUse` approve never overrides a
  static deny, plan-mode guard, skill grant or hard deny.
- R8. SDK lifecycle wiring (`crates/sdk/src/hooks_runtime.rs`,
  `hooks_runtime_turn.rs`, `harness.rs`, `session_context.rs`, `runtime.rs`,
  `compaction.rs`, `task_runtime.rs`, `subagent_runtime.rs`): hooks are built
  from config per session (`HookRunner` + `HookContext`). `SessionStart`
  fires on `create_session*` (source `startup`) and `get_session` (source
  `resume`; payload includes `source`, `model`, `profile`). `UserPromptSubmit`
  fires after `prompt_submitted`: a block records `hook_decision` plus a
  `<hook_result hook_event="UserPromptSubmit">` reminder and returns a turn
  without calling the model; allowed stdout/message context is injected as
  `user_prompt_submit_hook` reminders. `TurnStarted` fires with `turn_id`,
  `origin_kind` (`user` or `system_trigger` for hidden goal prompts),
  `origin_name` and `prompt`. `StopFailure` fires on failed turns (`error_type`,
  `error_message`) and `Interrupt` on cancelled turns (`turn_id`, `reason`).
  `SessionEnd` fires with reason `exit` on `end_session`/TUI exit and `archive`
  on session delete/`delete_session`; `SessionHeartbeat` fires every 60 s in
  the TUI only when configured. `PreCompact` fires before compaction
  (`trigger`, `token_count`) and `PostCompact` after it is applied
  (`trigger`, `estimated_token_count`). Task manager sink events translate
  `task_created` -> `TaskStarted` (matcher kind) and `task_completed` ->
  `Notification` (matcher `task.<status>`, payload `notification_type`,
  `title`, `severity`, `body`, `source_kind`, `source_id`, task id/status).
  Subagent parent events fire `SubagentStart` (matcher agent type, payload
  `agent_name`, `prompt` read from the child log) and `SubagentStop` (matcher
  agent type, payload `agent_name`, `response`). `UserPromptQueued` fires from
  the TUI queue (`prompt_id`, `prompt`, `queue_length`).
- R9. Child subagents inherit the session's `HookRunner` so tool hooks apply
  inside child turns; child prompts are never written into the parent wire
  log. Fail-open errors never break prompts, tool calls, compaction or tasks.
- R10. Packaging: new leaf crate `omnicode-hooks` (`limits`, `types`,
  `config`, `match`, `render`, `run`, `runner`; re-exports), workspace
  dependency; `crates/config/src/hooks.rs` + split `merge.rs`; protocol
  `HookDecision`; agent `turn_hooks.rs`; SDK `hooks_runtime.rs` +
  `hooks_runtime_turn.rs`; TUI `hooks_live.rs`. Prompt-surface fixtures stay
  unchanged (no hooks configured -> no payload changes).

## Tests

- `crates/hooks/src/types.rs`, `match.rs`, `run.rs`, `config.rs` unit tests:
  event names roundtrip, env/timeout validation, matcher/selection/dedupe,
  block-wins/default reason, exit/JSON matrix, payload base fields.
- `crates/hooks/tests/runner.rs` (4): exit codes allow/block/fail-open/crash,
  stdout JSON decisions + message, stdin payload/cwd/env isolation, timeout
  process-group kill + missing-cwd fail-open.
- `crates/hooks/tests/decisions.rs` (5): matcher/dedupe/parallel, block wins
  over approve with decision payload, approve resolution + prompt render,
  config section drives hook set + payload base, failed/timed-out counting.
- `crates/agent/tests/hooks.rs` (6): PreToolUse block + PostToolUseFailure,
  approve turns ask into allow without approval, approve never overrides
  hard-deny, PermissionRequest/Result around approval, Stop block
  continuation, Stop continuation cap (8).
- `crates/sdk/tests/hooks.rs` (4) + `hooks_lifecycle.rs` (2): UserPromptSubmit
  block skips model call, UserPromptSubmit context injection, PreToolUse block
  + PostToolUseFailure through SDK, SessionStart startup/resume + TurnStarted
  + SessionEnd exit, Pre/PostCompact around manual compaction, TaskStarted +
  Notification from the task sink.

### 0024b — `crates/plugins`: manifest, validation, sources, contributions

- R11. Manifest (`crates/plugins/src/manifest.rs`): `omnicode.plugin.json` or
  `.omnicode-plugin/plugin.json` (first wins); JSON object with `name` matching
  `[a-z0-9][a-z0-9_-]{0,63}`, optional `version` (semver), `description`,
  `author`, `homepage`, `license`, `keywords`, `engines.omnicode` (semver
  range checked against host `0.1.0`), `permissions` (subset of `hooks`,
  `commands`, `mcpServers`), and declarative contributions: `skills` (string
  or list of `./` dirs), `agents` (`./` dirs), `commands` (`./` dirs or `.md`
  files), `mcpServers` (map of MCP server configs), `hooks` (hook rules),
  `instructions` (inline strings or `./` file paths). Unknown fields are
  rejected. Executable fields `tools`, `apps`, `inject`, `bootstrap` are
  rejected outright. `permissions` must include every executable surface used
  (`hooks`, `commands`, `mcpServers`); under-declaring is an error and the
  plugin contributes nothing. Errors carry plugin id, manifest path and field.
- R12. Path safety: every `./` path is canonicalized and must stay inside the
  plugin root (symlink escapes rejected); non-`./` paths are rejected;
  instruction fields are capped at 32 KiB each, total plugin instructions at
  64 KiB per prompt (excess skipped with a diagnostic); command bodies at
  64 KiB; at most 128 command paths and 64 hooks per plugin. Plugin hook rules
  run with the plugin root as default `cwd` and receive `OMNICODE_PLUGIN_ROOT`
  and `OMNICODE_HOME` in env.
- R13. Sources (`sources.rs`): installed records in `<home>/plugins/installed.json`
  (versioned), managed copies in `<home>/plugins/managed/<id>/`. `install_local`
  validates, stages, swaps atomically (backup/restore on failure), loads the
  managed copy and upserts the record; `uninstall` removes record + managed
  copy; `set_enabled` toggles the installed flag. `[plugins] enabled` (allow-list
  when non-empty) and `disabled` (always wins) config lists filter installed
  state (`PluginsSection::allows`). Broken plugins are skipped with diagnostics.
- R14. Contributions (`contributions.rs`): enabled plugins contribute skill
  dirs (`SkillSource::Plugin`, lowest priority), agent dirs (`plugin` scope
  below user/project), MCP servers namespaced `<plugin>__<server>` with `./`
  paths normalized to absolute, hook rules (merged with config `[[hooks]]`),
  slash commands (`<plugin>:<command>`) and system-prompt instruction blocks
  (`## Plugin: <id>`). `PluginContributions` aggregates all of it plus
  diagnostics.
- R15. Commands (`commands.rs`): Markdown files with optional YAML frontmatter
  (`name`, `description`); name derived from path relative to the plugin root
  (`commands/frontend/component.md` -> `frontend/component`); description
  defaults to the first non-empty body line (truncated to 240 chars) or
  `No description provided.`; `$ARGUMENTS` is substituted, or args appended as
  `ARGUMENTS: <text>` when the body has no placeholder.
- R16. SDK wiring (`crates/sdk/src/plugins_runtime.rs`): skill roots include
  plugin dirs (`build_session_registry`, `Harness::skills_catalog`,
  `compaction_env`, TUI `skill_rows`); subagent discovery adds plugin agent
  dirs (`build_subagent_runner`, `resolve_main_profile`, TUI
  `subagent_rows`); MCP bridge merges plugin servers (`load_all_server_configs`,
  `attach_servers_with_config`); hook runner merges plugin hooks with config
  hooks (`runner_for`, used by all lifecycle hooks); plugin instructions flow
  into `instruction_delta::sync_before_delivery` under the `plugins` key.
  Disabling or uninstalling a plugin removes every contribution.
- R17. Packaging: new crate `omnicode-plugins` (`limits`, `error`, `manifest`,
  `manifest_paths`, `sources`, `commands`, `contributions`); config
  `crates/config/src/plugins.rs`; SDK `plugins_runtime.rs`; TUI pages
  `pages/plugins.rs` + `plugins_cmd.rs` + `completion_list.rs`.

## Tests (0024b)

- `crates/plugins/tests/manifest.rs` (6): valid manifest surfaces + nested
  fallback + missing manifest; executable fields rejected (`tools`, `apps`,
  `inject`, `bootstrap`); permissions required per executable surface and
  unknown permission rejected; engines mismatch/invalid semver, bad name,
  unknown field, bad version; path escape (non-`./` and symlink) rejected;
  plugin hook def cwd/env (`OMNICODE_PLUGIN_ROOT`, `OMNICODE_HOME`).
- `crates/plugins/tests/sources.rs` (3): install/upgrade/disable/uninstall and
  contributions (skills, agents, commands + rendering, hooks, instructions,
  config allow/deny lists); broken plugin skipped with diagnostic; instruction
  budget bounded at 64 KiB.
- `crates/sdk/tests/plugins.rs` (1): enabled plugin contributes skill catalog
  entry, agent dir, hook runner, namespaced MCP server, command rendering and
  durable `plugins` instruction baseline; disabling removes all of them.

### 0024c — `/plugins` TUI + plugin command dispatch

- R18. `/plugins` slash command (`crates/tui/src/pages/plugins_cmd.rs`):
  `[list] | install <path> | info <id> | enable <id> | disable <id> |
  remove <id> | reload`, with usage errors; `list` prints installed rows with
  version/enabled/source; `info` prints manifest summary (path, counts,
  command names); install/enable/disable/remove/reload call the plugin crate
  and report notice/error in the transcript.
- R19. `/plugins` page (`pages/plugins.rs`): `Installed Plugins (N)` takeover
  listing id, version, `[enabled]`/`[disabled]`, source; keys `↑↓`/`j k`,
  `Space` toggle, `u` update from source, `d` + `y/n` remove confirm, `r`
  reload, `Esc`/`q` close.
- R20. Plugin command dispatch and completion (`completion_list.rs`,
  `completion.rs`, `arg_completion.rs`, `slash.rs`): `/plugins` has arg
  completions; dynamic `<plugin>:<command>` rows appear in the slash popup
  (fuzzy matched, listed after builtin matches), accept with Tab/Enter, and
  `/<plugin>:<command> <args>` renders the prompt and submits it as a user
  prompt. Command count 30 -> 31 (slash tests updated to `(1/31)`, `(23/31)`).

## Tests (0024c)

- `crates/tui/tests/plugins_page.rs` (3): parser + command metadata +
  completions; page list/toggle/remove and slash install/list/info/dispatch/
  disable/enable/reload/remove flows with a temp-home fixture; `u` update
  reinstalls a bumped source version.

