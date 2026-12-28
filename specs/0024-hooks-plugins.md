# 0024 — External hooks & plugins

Status: **0024a implemented 2026-12-28**; 0024b (plugins) and 0024c (`/plugins` TUI) planned.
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

## 0024b — `crates/plugins` (planned)

Manifest (`omnicode.plugin.json` / `.omnicode-plugin/plugin.json`), validation
(executable fields rejected, permissions required per executable surface,
`engines.omnicode` semver), sources (local dir + `<home>/plugins/`, atomic
install/upgrade/uninstall, enabled list), contributions (skills, agents,
mcpServers, hooks, commands, instructions), plugin slash commands; tests per
W1-13.

## 0024c — `/plugins` TUI (planned)

`/plugins` page (list/enabled/install/remove/update), plugin command dispatch
and completions; tests per W1-14.
