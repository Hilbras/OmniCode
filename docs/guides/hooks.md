---
title: Hooks
description: External hook rules, 20 events, stdin JSON payloads, exit/JSON decisions and fail-open behavior.
---

# Hooks

Hooks run your own scripts when OmniCode reaches a lifecycle point. They are configured with
`[[hooks]]` rules in `config.toml` and are fail-open by design: a hook error, crash or timeout
never blocks your work. Do not use hooks as a sole security barrier — use permissions and approvals
for that.

## Configuration

Each rule has exactly six fields (unknown fields fail config load):

```toml
[[hooks]]
event = "PreToolUse"
matcher = "Bash"
command = "node ~/.omnicode/hooks/block-dangerous.mjs"
timeout = 5
cwd = "/path/to/project"
env = { OMNI_HOOK_TOKEN = "abc" }
```

| Field | Required | Meaning |
| --- | --- | --- |
| `event` | yes | One of the 20 event names below |
| `matcher` | no | Regex matched against the event target; omitted or empty matches all |
| `command` | yes | Shell command run with `/bin/sh -c` (`cmd /C` on Windows) |
| `timeout` | no | 1–600 seconds, default 30 |
| `cwd` | no | Working directory; defaults to the session project directory |
| `env` | no | Extra environment variables (identifier keys, at most 64) |

Matching hooks run in parallel. Rules with identical `command` values run once. Layered config: a
non-empty project/global `[[hooks]]` list replaces the layer below; managed tier wins.

## Events

| Event | Matcher target | Blockable | When |
| --- | --- | --- | --- |
| `UserPromptSubmit` | prompt text | yes | After the prompt is recorded, before the model call |
| `UserPromptQueued` | queued prompt text | no | When input is queued while a turn runs |
| `PreToolUse` | tool name | yes | Before permission/approval adjudication (after static denies) |
| `PostToolUse` | tool name | no | After a tool call succeeds |
| `PostToolUseFailure` | tool name | no | After a tool call fails or is blocked |
| `Stop` | empty | yes | When the model would finish the turn with no tool calls |
| `StopFailure` | error type | no | After a turn fails |
| `Interrupt` | empty | no | When a turn is cancelled |
| `TurnStarted` | origin kind (`user`, `system_trigger`) | no | When a turn begins |
| `PermissionRequest` | tool name | no | Just before waiting for user approval |
| `PermissionResult` | tool name | no | After an approval decision |
| `SessionStart` | `startup` or `resume` | no | After a session is created or opened |
| `SessionEnd` | `exit` or `archive` | no | When a session closes or is deleted |
| `SessionHeartbeat` | empty | no | Every 60 s in the TUI when configured |
| `SubagentStart` | agent type | no | Before a subagent runs |
| `SubagentStop` | agent type | no | After a subagent completes or fails |
| `TaskStarted` | task kind (`process`, `agent`, `question`) | no | When a background task starts |
| `Notification` | `task.<status>` | no | When a background task reaches a terminal state |
| `PreCompact` | `auto` or `manual` | no | Before compaction begins |
| `PostCompact` | `auto` or `manual` | no | After compaction is applied |

Auxiliary model calls (title generation, compression summaries, future side tasks) do **not** fire
these main-loop hook events. They emit observer-only ephemeral SDK events `pre_auxiliary_call` /
`post_auxiliary_call` instead (see [Events](../reference/events.md)). `PreCompact` / `PostCompact`
still fire around the compaction run that contains a compression summary call.

## Payload

Each hook receives a JSON object on stdin with base keys:

```json
{
  "hook_event_name": "PreToolUse",
  "session_id": "s-...",
  "session_title": "Fix the login page",
  "client_type": "omnicode_code_cli",
  "cwd": "/path/to/project",
  "tool_name": "Bash",
  "tool_input": { "command": "rm -rf /" },
  "tool_call_id": "call_1"
}
```

Event fields are snake_case. For example `PostToolUse` adds `tool_output` (2000-char excerpt);
`PostToolUseFailure` adds `error {type, message}`; `TurnStarted` adds `turn_id`, `origin_kind`,
`origin_name`, `prompt`; `SessionStart` adds `source`, `model`, `profile`; `PreCompact` adds
`trigger`, `token_count`; `PostCompact` adds `trigger`, `estimated_token_count`; `TaskStarted` adds
`task_id`, `kind`, `description`, `status`, `detached`, `started_at`; `Notification` adds
`notification_type`, `title`, `severity`, `body`, `source_kind`, `source_id`, `task_id`, `status`.

## Decisions

| Exit code | Meaning | Effect |
| --- | --- | --- |
| `0` | Allow | Continue; stdout may add context for prompt/stop events |
| `2` | Block | Stop the operation; stderr is the reason |
| other non-zero | Script error | Fail open (allow) |
| timeout / crash / spawn error | — | Fail open (allow) |

On exit 0, stdout can be a JSON object:

```json
{
  "hookSpecificOutput": {
    "permissionDecision": "deny",
    "permissionDecisionReason": "Use rg instead of grep"
  }
}
```

`permissionDecision` is `approve` or `deny`; `permissionDecisionReason` is the reason. A top-level
`message` (or `hookSpecificOutput.message`) is used as context text. Across multiple matching hooks
**a block wins over an approve**. An approve turns an `ask` into an allow but never overrides a
static deny, hard-deny, plan-mode guard or shell-policy deny.

## Stop continuations

A blocking `Stop` hook appends the reason as an injected reminder and continues the turn, capped at
8 continuations per turn.

## Recording

Whenever at least one hook matched, OmniCode records a durable `hook_decision` event:

```json
{
  "event": "PreToolUse",
  "target": "Bash",
  "action": "block",
  "reason": "Blocked: rm -rf",
  "matched": 1,
  "failed": 0
}
```

`failed` counts hooks that timed out, errored or exited non-zero (except exit 2).

## Environment

Hooks receive only a minimal inherited environment (`PATH`, `HOME`, `USER`, `TMPDIR`, `TMP`, `TEMP`,
`SHELL`, `LANG`, `LC_ALL`) plus the rule's `env`. Ambient secrets are not inherited.
