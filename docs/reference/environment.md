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
| `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP` | Allow public plain `http://` provider endpoints; only the exact value `1` enables it (loopback/private HTTP is always allowed) |
| `OMNICODE_MANAGED_CONFIG` | Path of the managed config document; wins sections and policy statements over the user file. Default when unset: `/etc/omnicode/config.toml` if it exists |
| `OMNICODE_MODEL_OUTPUT_FORMAT` | Default prompt-mode output format (`text` or `stream-json`); the `--output-format` flag wins and the variable is ignored outside prompt mode |

## Managed account & auth

| Variable | Purpose |
| --- | --- |
| `OMNICODE_OAUTH_HOST` | Override the OAuth/device-flow host for `omnicode login` (also pins the region when it matches a profile host) |
| `OMNICODE_AUTH_HOST` | Legacy alias of `OMNICODE_OAUTH_HOST` |
| `OMNICODE_BASE_URL` | Override the managed API base URL (defaults per region: `.../coding/v1`) |

## Daemon

| Variable | Purpose |
| --- | --- |
| `OMNICODE_PASSWORD` | Optional second root secret for the local daemon (exchanged for `read`/`interactive` sessions or used as an `admin` bearer credential); unset disables password auth |
| `OMNICODE_NO_BROWSER` | Set to `1`/`true` to stop `omnicode web` from opening a browser (same as `--no-open`) |
| `OMNICODE_DAEMON_DEBUG` | Set to `1`/`true` to enable the admin-only `/api/v1/debug/*` routes (same as `[daemon].debug = true`) |
| `OMNICODE_WEB_DIR` | Built web renderer directory served by `omnicode web` / the daemon (defaults to discovering `apps/web/dist` from cwd ancestors or next to the executable) |

## Terminal UI

| Variable | Purpose |
| --- | --- |
| `OMNICODE_EDITOR_FILE` | Set by the TUI external-editor launcher (`/editor`, Editor page) to the temporary draft file path passed to the editor command |

Terminal UI preferences (`theme`, `editor`, `notifications`, `auto_update`) live in `<home>/tui.toml`
and are reloaded with `/reload-tui`; a custom palette lives in `<home>/themes/custom.toml`
(`/custom-theme [edit|reset]`). See the [Terminal UI guide](../guides/tui.md).

## Provider parity

| Variable | Purpose |
| --- | --- |
| `OMNICODE_MODEL_NAME` | Enable an in-memory provider/model synthesized from env (never written to config); unset/blank disables |
| `OMNICODE_MODEL_API_KEY` | Required key for the env model (startup error when `NAME` is set and the key is missing) |
| `OMNICODE_MODEL_PROVIDER_TYPE` | `omnicode` (default), `anthropic`, `openai`, `openai-responses`, `google`, `vertex` (aliases accepted) |
| `OMNICODE_MODEL_BASE_URL` | Env-model base URL override (per-type default otherwise) |
| `OMNICODE_MODEL_MAX_CONTEXT_SIZE` | Env-model context window (positive integer; default `262144`) |
| `OMNICODE_MODEL_MAX_OUTPUT_SIZE` | Env-model max output tokens |
| `OMNICODE_MODEL_CAPABILITIES` | Comma-separated capabilities (default `image_in,thinking`) |
| `OMNICODE_MODEL_DISPLAY_NAME` | Env-model display name |
| `OMNICODE_MODEL_REASONING_KEY` | OpenAI-compatible reasoning field override |
| `OMNICODE_MODEL_ADAPTIVE_THINKING` | Boolean adaptive-thinking opt-in |
| `OMNICODE_MODEL_THINKING_EFFORT` | Default reasoning effort for the env model |
| `OMNICODE_CUSTOM_HEADERS` | Newline-separated `Name: Value` headers applied only to provider requests (lowest precedence; auth wins) |
| `GOOGLE_CLOUD_PROJECT` | Vertex AI project id (fallback `VERTEX_PROJECT`) |
| `GOOGLE_CLOUD_LOCATION` | Vertex AI location (fallback `VERTEX_LOCATION`, regional host inference, then `us-central1`) |
| `GOOGLE_VERTEX_BASE_URL` | Base URL override for the `vertex` preset |
| `GOOGLE_GEMINI_BASE_URL` | Base URL override for the `gemini` preset |

`OMNICODE_MODEL_*` settings are validated when the SDK harness opens (bad integers, booleans or an
unknown provider type fail startup). An explicit `-m`/`--model` or session `/model` override wins
over the env model.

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
`OMNICODE_SANDBOX_WRITE_ROOTS`, `OMNICODE_SANDBOX_DENY_READ_PATHS`,
`OMNICODE_SANDBOX_CGROUP_MEMORY_MB`, `OMNICODE_SANDBOX_CGROUP_PIDS_MAX`,
`OMNICODE_SANDBOX_HELPER`, `OMNICODE_SANDBOX_CGROUP_ROOT`.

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
`VERTEXAI_API_KEY`, `XAI_API_KEY`, `GROQ_API_KEY`, `DASHSCOPE_API_KEY`, `MINIMAX_API_KEY`,
`DEEPSEEK_API_KEY`, `MISTRAL_API_KEY`, `HUGGINGFACE_API_KEY`, `CLINE_API_KEY`,
`OPENROUTER_API_KEY`, `OPENCODE_API_KEY`, `NVIDIA_API_KEY`, `NARA_API_KEY`,
`TOKENHARBOR_API_KEY`). Custom provider
entries can add `api_key_envs = ["KEY_SECONDARY", ...]` for a multi-key pool; each listed variable
may also hold a comma/newline separated key list.
