---
title: Tasks & cron
description: Background task supervision, WaitFor, cron schedules and durable automations.
---

# Tasks & cron

## Background tasks

`Bash` commands can run in the background (explicitly or automatically on timeout when
`bash_auto_background_on_timeout` is true). Background tasks are supervised processes with durable
records.

### Tools

| Tool | Purpose |
| --- | --- |
| `TaskList` | List tasks (active or all, bounded) |
| `TaskOutput` | Read output tail/preview |
| `TaskStop` | Stop a task |
| `WaitFor` | Wait for a task or all tasks (max 90 s timeout) |

### Supervision

Each task runs in its own process group with stdin closed, log tee to `<session>/tasks/<id>.log`
and a bounded output preview (32 KiB). On timeout or stop the supervisor sends SIGTERM, waits a
grace period (5 s), then SIGKILL. A timeout watcher polls with an injectable clock.

Terminal tasks produce a synthetic notification delivered to the agent as a user message unless
`WaitFor`/`TaskStop` already reported the result. The TUI shows completion cards and a `/tasks`
browser with output detail and stop confirmation.

### Config

```toml
[background]
max_running_tasks = 8
keep_alive_on_exit = false
bash_auto_background_on_timeout = true
bash_task_timeout_s = 600
print_background_mode = "drain"   # exit | drain | steer (print mode)
print_wait_ceiling_s = 3600
print_max_turns = 100
```

## Cron jobs

Cron jobs schedule prompts in the current session. Schedules accept:

- Standard 5-field cron (`minute hour day-of-month month day-of-week`)
- Duration (`30m`, `2h`)
- Every-phrase (`every monday 9am`, `every 5 minutes`)
- ISO one-shot timestamps

Tools: `CronCreate`, `CronList`, `CronDelete`. Jobs live in `<session>/cron.json` and survive
resume; they do not carry into new sessions.

### Behavior

- **Jitter** — recurring fires shift forward by at most 10% of the period (cap 15 min); one-shots
  at `:00`/`:30` shift forward by at most 90 s.
- **Coalescing** — fires due while the session is busy are held and delivered at the next idle
  moment; missed ideal fires collapse into one delivery with `coalesced_count`.
- **Stale** — recurring jobs older than 7 days fire once with `stale = true` and auto-delete.
- **Limits** — at most 50 live jobs per session, prompt ≤ 8 KiB, impossible dates rejected.
- **At-most-once** — durable executions ledger (`cron-executions.json`) with claims, watchdog and
  a tick lock.

### Config

```toml
[cron]
disabled = false
timeout_s = 600
grace_minutes = 5
catch_up_missed = true
no_jitter = false
no_stale = false
timezone = "UTC"
```

## Automations

Automations are durable, home-level scheduled actions stored in `<home>/cron/automations.json`.
They can trigger prompts or shell scripts on a schedule, with retries (3 attempts, 30 s delay),
late-run marking, a leader lease (`cron/.leader.lease`) and a per-home parallel job cap (default 4).

Tools: `AutomationCreate`, `AutomationList`, `AutomationPause`, `AutomationResume`,
`AutomationDelete`.

```toml
[automation]
enabled = true
timezone = "UTC"
max_parallel_jobs = 4
```

The TUI `/tasks` page lists scheduled rows alongside background tasks.
