---
title: Environment variables
description: Runtime environment variables recognized by OmniCode.
---

# Environment variables

Environment variables override configuration values where noted. Blank or malformed values are
ignored for typed overrides.

## Core

| Variable | Purpose |
| --- | --- |
| `OMNICODE_HOME` | Home directory (default `~/.omnicode`) |
| `OMNICODE_IDENTITY_NAME` | Product name override |
| `OMNICODE_IDENTITY_SLUG` | Product slug override |
| `OMNICODE_NOTIFY_USER` | Enable the `NotifyUser` tool when truthy |
| `OMNICODE_DANGEROUS_COMMAND_GUARD` | `false` disables the dangerous-command guard |
| `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP` | Allow plain HTTP provider endpoints |

## Managed account & auth

| Variable | Purpose |
| --- | --- |
| `OMNICODE_OAUTH_HOST` | Override the OAuth/device-flow host for `omnicode login` (also pins the region when it matches a profile host) |
| `OMNICODE_AUTH_HOST` | Legacy alias of `OMNICODE_OAUTH_HOST` |
| `OMNICODE_BASE_URL` | Override the managed API base URL (defaults per region: `.../coding/v1`) |

## Memory & feature flags

| Variable | Purpose |
| --- | --- |
| `OMNICODE_EXPERIMENTAL_MEMORY` | Memory feature gate (default on) |
| `OMNICODE_EXPERIMENTAL_FILE_RESTORE` | Enable history-backed `RestoreFile` / `/restore` (default off) |
| `OMNICODE_MEMORY_ENABLED` | `[memory].enabled` override |
| `OMNICODE_MEMORY_DIR` | Store directory override |
| `OMNICODE_MEMORY_MAX_CONTENT_CHARS` | Content cap override |

## Media

| Variable | Purpose |
| --- | --- |
| `OMNICODE_IMAGE_MAX_EDGE_PX` | `[image].max_edge_px` override (positive integer; default 2000) |
| `OMNICODE_IMAGE_READ_BYTE_BUDGET` | `[image].read_byte_budget` override (positive bytes; default 262144) |
| `OMNICODE_FFMPEG` | `ffmpeg` command used for video first-frame extraction (default `ffmpeg`) |

## Export & transfer

| Variable | Purpose |
| --- | --- |
| `OMNICODE_EXPORT_PASSWORD` | Password for `session export-zip --encrypt` and encrypted `session import-zip` (Argon2id + XChaCha20-Poly1305) |

## Loop control

`OMNICODE_MAX_STEPS`, `OMNICODE_RETRY_MAX_RETRIES`, `OMNICODE_RETRY_BASE_DELAY_MS`,
`OMNICODE_RETRY_MAX_DELAY_MS`, `OMNICODE_RETRY_JITTER`, `OMNICODE_STALL_GUARD`,
`OMNICODE_STALL_CAP`, `OMNICODE_REPEAT_BREAKER`, `OMNICODE_REPEAT_REMINDER_CAP`,
`OMNICODE_REPEAT_HARD_CAP`, `OMNICODE_TEXT_LOOP_BREAKER`, `OMNICODE_TEXT_LOOP_WINDOW`,
`OMNICODE_TEXT_LOOP_REMINDER_CAP`, `OMNICODE_TEXT_LOOP_HARD_CAP`, `OMNICODE_MAX_OUTPUT_TOKENS`.

## Compaction

`OMNICODE_COMPACTION_AUTO`, `OMNICODE_COMPACTION_MODEL`, `OMNICODE_COMPACTION_KEEP_TOKENS`,
`OMNICODE_COMPACTION_TOOL_OUTPUT_MAX_CHARS`, `OMNICODE_COMPACTION_CLEAR_TOOL_RESULTS`,
`OMNICODE_COMPACTION_TRIGGER_RATIO`, `OMNICODE_COMPACTION_HYGIENE_RATIO`.

## Credential pool & stream watchdog

| Variable | Purpose |
| --- | --- |
| `OMNICODE_RATE_LIMIT_COOLDOWN_MS` | Default per-key cooldown after 429 (default 30000) |
| `OMNICODE_SERVER_COOLDOWN_MS` | Per-key cooldown after 5xx failures (default 10000) |
| `OMNICODE_RETRY_AFTER_CAP_MS` | Maximum provider retry-after waited inside one call (default 5000) |
| `OMNICODE_RATE_LIMIT_BACKOFF_BASE_MS` | Base exponential backoff when a 429 has no retry-after (default 1000) |
| `OMNICODE_RATE_LIMIT_BACKOFF_MAX_MS` | Backoff cap (default 4000) |
| `OMNICODE_STREAM_IDLE_TIMEOUT_MS` | SSE idle watchdog window in ms (default 120000; alias `OMNICODE_STREAM_WATCHDOG_MS`) |

## Sandbox

`OMNICODE_SANDBOX_MODE`, `OMNICODE_SANDBOX_BACKEND`, `OMNICODE_SANDBOX_NETWORK`,
`OMNICODE_SANDBOX_WRITE_ROOTS`.

## Subagents & swarm

`OMNICODE_SUBAGENT_TIMEOUT_MS`, `OMNICODE_SUBAGENT_MAX_CONCURRENT_CHILDREN`,
`OMNICODE_SUBAGENT_MAX_SPAWN_DEPTH`, `OMNICODE_SUBAGENT_ORCHESTRATOR_ENABLED`,
`OMNICODE_SUBAGENT_AUTO_RESUME`, `OMNICODE_SUBAGENT_VISION`, `OMNICODE_EXTRA_AGENT_DIRS`,
`OMNICODE_SWARM_TIMEOUT_MS`, `OMNICODE_AGENT_SWARM_MAX_CONCURRENCY`.

## Background tasks

`OMNICODE_BACKGROUND_MAX_RUNNING_TASKS`, `OMNICODE_BACKGROUND_BASH_TASK_TIMEOUT_S`,
`OMNICODE_BACKGROUND_PRINT_BACKGROUND_MODE`, `OMNICODE_BACKGROUND_PRINT_WAIT_CEILING_S`,
`OMNICODE_BACKGROUND_PRINT_MAX_TURNS`, `OMNICODE_BACKGROUND_KEEP_ALIVE_ON_EXIT`,
`OMNICODE_BASH_AUTO_BACKGROUND`.

## Cron & automation

`OMNICODE_DISABLE_CRON`, `OMNICODE_CRON_TIMEOUT`, `OMNICODE_CRON_GRACE_MINUTES`,
`OMNICODE_CRON_CATCH_UP_MISSED`, `OMNICODE_CRON_NO_JITTER`, `OMNICODE_CRON_NO_STALE`,
`OMNICODE_CRON_TIMEZONE`, `OMNICODE_CRON_MAX_PARALLEL_JOBS`, `OMNICODE_AUTOMATIONS_ENABLED`.

## Skills

`OMNICODE_USER_GENERIC_SKILLS` — set `false` to disable `~/.agents/skills`.

## Provider API keys

Presets read their standard variables (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `GEMINI_API_KEY`,
`XAI_API_KEY`, `GROQ_API_KEY`, `DASHSCOPE_API_KEY`, `MINIMAX_API_KEY`, `DEEPSEEK_API_KEY`,
`MISTRAL_API_KEY`, `HUGGINGFACE_API_KEY`, `CLINE_API_KEY`, `OPENROUTER_API_KEY`,
`OPENCODE_API_KEY`, `NVIDIA_API_KEY`, `NARA_API_KEY`, `TOKENHARBOR_API_KEY`). Custom provider
entries can add `api_key_envs = ["KEY_SECONDARY", ...]` for a multi-key pool; each listed variable
may also hold a comma/newline separated key list.
