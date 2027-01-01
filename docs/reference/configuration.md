---
title: Configuration
description: Every configuration section and field in config.toml.
---

# Configuration

OmniCode reads TOML configuration from `~/.omnicode/config.toml` (or `<home>/config.toml`). Sections reject unknown fields (`deny_unknown_fields`). Environment variables override config values where noted.

Ordinary settings merge across config layers (by layer order, managed winning wholesale). Hosts load through `omnicode_config::layered::read_layered` (the daemon, the SDK session runtime and the CLI): the user's `<home>/config.toml` merges with the managed document named by `OMNICODE_MANAGED_CONFIG` (or `/etc/omnicode/config.toml` when present). A section set by the managed document replaces the user's wholesale and cannot be written through the daemon's `PUT /api/v1/config` (`403 managed_policy`); policy statements always rank below.

Policy statements always assemble lowest to highest precedence: **repository/project → user/global
→ organization → managed**, regardless of layer array order. Later matching statements win; user
overrides repo, and org/managed override both. `Layer::Org` carries policy statements only.

## `[model]`

| Field | Default | Meaning |
| --- | --- | --- |
| `provider` | `"anthropic"` | Default provider id |
| `model` | `""` | Default model id (empty = provider default) |
| `effort` | `"medium"` | Reasoning effort: `low`, `medium`, `high` |
| `context_window` | `0` | Legacy context-window fallback in tokens (0 = unknown; `[models.<alias>].max_context_size` wins) |

## `[models.<alias>]`

Per-model metadata overrides, keyed by `provider/model` (exact key wins) or a bare model id.
Merge order: override > catalog caches > preset/heuristic. Layers merge field-wise per alias;
managed replaces the map wholesale.

| Field | Meaning |
| --- | --- |
| `max_context_size` | Context window in tokens (drives compaction thresholds) |
| `max_output_size` | Max output tokens sent on requests |
| `thinking_effort` | Default reasoning effort override (`low`, `medium`, `high`, …) |
| `capabilities` | Capability list (`image_in`, `video_in`, `thinking`, …) replacing heuristics and gating `ReadMediaFile` |
| `reasoning_key` | OpenAI-compatible reasoning field (`reasoning_content`, `reasoning_details`, `reasoning`, or custom) |
| `adaptive_thinking` | Anthropic adaptive thinking (`thinking: { type: "adaptive" }`) |
| `display_name` | Human-readable display name |

`[providers.<id>].custom_headers` attaches extra HTTP headers to provider requests (env
`OMNICODE_CUSTOM_HEADERS` merges underneath; auth headers always win); `OMNICODE_MODEL_*` supplies an in-memory provider/model — see [Environment variables](environment.md#provider-parity).

## `[identity]`

| Field | Default | Meaning |
| --- | --- | --- |
| `name` | `"OmniCode"` | Product name in the prompt |
| `slug` | derived from name | Slug used in paths/identifiers |

Env: `OMNICODE_IDENTITY_NAME`, `OMNICODE_IDENTITY_SLUG`.
## `[permissions]`

| Field | Default | Meaning |
| --- | --- | --- |
| `mode` | `auto` | `manual`, `auto`, `yolo` |
| `default_plan_mode` | `false` | Start sessions in plan mode |
| `hard_deny` | `["~/.ssh/**", "~/.aws/**", "~/.gnupg/**", "**/.env", "**/.env.*"]` | Paths never allowed |
| `dangerous_command_guard` | `true` | Tree-sitter-bash dangerous-command guard |
| `exec_policy` | none | Path to the exec-policy JSON file (relative to the OmniCode home) |

## `[sandbox]`

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Enforce the sandbox when available |
| `net_allow` | `[]` | Network allowlist (empty = deny) |
| `mode` | derived | `off`, `auto`, `required` |
| `backend` | none | Backend pin (`bwrap`, `bwrap+landlock`, `landlock`, `seccomp`, `seatbelt`, `appcontainer`) |
| `network_shared` | `false` (or true when `net_allow` non-empty) | Share host network |
| `write_roots` | `[]` | Workspace write allowlist |
| `deny_read_paths` | `[]` | Paths never readable (Landlock; `bwrap`/`seccomp` refuse) |
| `cgroup_memory_mb` | none | cgroup v2 `memory.max` limit in MiB (writable v2 root required) |
| `cgroup_pids_max` | none | cgroup v2 `pids.max` limit |

Env: `OMNICODE_SANDBOX_MODE`, `OMNICODE_SANDBOX_BACKEND`, `OMNICODE_SANDBOX_NETWORK`, `OMNICODE_SANDBOX_WRITE_ROOTS`, `OMNICODE_SANDBOX_DENY_READ_PATHS`, `OMNICODE_SANDBOX_CGROUP_MEMORY_MB`, `OMNICODE_SANDBOX_CGROUP_PIDS_MAX`; helper/root overrides `OMNICODE_SANDBOX_HELPER`, `OMNICODE_SANDBOX_CGROUP_ROOT`.

## `[policy]`

Ordered `{ effect, action, resource }` statements gating access to providers, tools, integrations,
MCP servers, skills, plugins and web search providers. Policy is separate from provider config and
credentials. Statements use `*`/`?` wildcard resources; later matching statements win and no match
allows the gate. Statements are concatenated from repo/project config, user/global config, org
delivery (`Layer::Org`) and managed config in that precedence order.

| Field | Meaning |
| --- | --- |
| `effect` | `allow` or `deny` |
| `action` | One of the actions below |
| `resource` | Wildcard pattern matched against the action's resource |

| Action | Resource |
| --- | --- |
| `provider.use` | Provider id (gates main, auxiliary and child provider resolution) |
| `tool.use` | `<perm-action>:<resource>`; `tool.use` denies refuse calls, allow never grants permission |
| `integration.connect` | Integration id |
| `integration.use` | `<id>#<account>`, or bare `<id>` when no account backs the use |
| `mcp.use` | MCP server name (denied servers are not connected) |
| `skill.use` | Skill name (filtered from catalogs/prompt listings) |
| `plugin.use` | Installed plugin id (all plugin contributions removed when denied) |
| `websearch.use` | Web search provider id (`provider_id()` on the host port, or reported provider) |

`tool.use` permission actions are `shell:<command>` for `Bash`, `read:<path>` for `Read` (and
`NotebookEdit` read), `edit:<path>` for `Write`/`Edit`/`ApplyPatch`/`NotebookEdit` writes,
`grep:<pattern>` / `glob:<pattern>` for search tools, `skill:<name>`, `websearch:<query>`, and the
lowercased tool name with resource `*` for other tools.

```toml
[policy]
statements = [
  { effect = "deny", action = "provider.use", resource = "*" },
  { effect = "allow", action = "provider.use", resource = "anthropic" },
  { effect = "deny", action = "tool.use", resource = "shell:git push *" },
  { effect = "deny", action = "mcp.use", resource = "legacy-server" },
  { effect = "deny", action = "plugin.use", resource = "untrusted-*" },
  { effect = "allow", action = "websearch.use", resource = "exa" },
]
```

Legacy top-level `enabled_providers = ["anthropic"]` and `disabled_providers = ["openai"]` migrate
into `provider.use` statements ahead of `[policy]` statements (enabled list implies a preceding
`provider.use = "*"` deny; an empty enabled list denies all providers). Rewriting config emits the
native `[policy]` form.

## `[compaction]`

| Field | Default | Meaning |
| --- | --- | --- |
| `auto` | `true` | Auto-compact near the context window |
| `model` | none | Optional summary model alias |
| `keep_tokens` | `30000` | Recent-context token budget |
| `tool_output_max_chars` | `4096` | Per-tool-output cap in recent context |
| `clear_tool_results` | `true` | Clear stale tool results before a request |
| `trigger_ratio` | `0.50` | Agent compressor trigger ratio |
| `hygiene_ratio` | `0.85` | Session hygiene safety-net ratio |
| `models` | `{}` | Per-model trigger map: `"substr"` or `"provider:substr"` → ratio (longest match wins) |
| `protect_first` | `3` | Protected head messages for compression boundaries |
| `protect_last` | `20` | Protected tail messages for compression boundaries |
| `min_context` | `64000` | Minimum context floor in tokens (capped at 85% of small windows) |
| `overflow_cooldown_secs` | `300` | Failure cooldown after provider-proven context overflow (`0` disables) |

Env: `OMNICODE_COMPACTION_AUTO`, `OMNICODE_COMPACTION_MODEL`, `OMNICODE_COMPACTION_KEEP_TOKENS`,
`OMNICODE_COMPACTION_TOOL_OUTPUT_MAX_CHARS`, `OMNICODE_COMPACTION_CLEAR_TOOL_RESULTS`,
`OMNICODE_COMPACTION_TRIGGER_RATIO`, `OMNICODE_COMPACTION_HYGIENE_RATIO`.

## `[image]`

Controls image processing before images are handed to the model across
`ReadMediaFile` reads.

| Field | Default | Meaning |
| --- | --- | --- |
| `max_edge_px` | `2000` | Longest-edge ceiling in pixels; larger images scale down proportionally |
| `read_byte_budget` | `262144` (256 KiB) | Per-image byte budget for default `ReadMediaFile` reads; `region`/`full_resolution` read-backs use the 3.75 MiB inline budget |

Env: `OMNICODE_IMAGE_MAX_EDGE_PX`, `OMNICODE_IMAGE_READ_BYTE_BUDGET` (positive
values override config; invalid values are ignored). Availability of
`ReadMediaFile` depends on model metadata (`image_in` / `video_in`); the SDK
consults `<home>/cache/models-dev-capabilities.json` when present, then the
built-in model-family metadata. `ReadMediaFile` also honours `OMNICODE_FFMPEG`
for optional video first-frame extraction.

## Language servers

`Lsp` resolves servers from project markers and optional `.omnicode/lsp.toml` overrides; see [LSP tooling](../guides/lsp.md) for schema, defaults and typed unavailable errors.

## `[budgets]`

Hard usage limits and optional cost pricing (enforced by the SDK runtime and
agent turn loop):

| Field | Default | Meaning |
| --- | --- | --- |
| `session.max_tokens` | unlimited | Cumulative token ceiling across the session (main + subagent completions, cached tokens included); `0` disables |
| `session.max_turns` | unlimited | Maximum prompts started in the session; the next prompt is refused with `budget_reached` |
| `session.max_wall_clock_seconds` | unlimited | Wall-clock ceiling from the session's first event |
| `agent.max_tokens` | unlimited | Per-agent (main agent or subagent run) token ceiling |
| `agent.max_turns` | unlimited | Per-agent turn ceiling |
| `agent.max_wall_clock_seconds` | unlimited | Per-agent wall-clock ceiling |
| `pricing.input_per_mtok`, `pricing.output_per_mtok`, `pricing.cache_read_per_mtok`, `pricing.cache_write_per_mtok` | `0` | Optional USD per million tokens for `usage_report().cost_usd` and `/usage` |

Limits stop new work at the boundary with a durable `budget_reached` event
(`{scope, limit, used, limit_value}`): before a prompt when session/agent
totals are already exhausted, and mid-turn before further model/tool work when
the current turn crosses a token or wall-clock bound. `GetContextRemaining`
reports configured budget used/limit/remaining lines; `/usage` adds a `Budgets`
section and an estimated cost when pricing is set.

## `[auxiliary.<task>]`

Per-task routes for auxiliary model calls. Tasks: `compression`, `title`, `search_summary`,
`vision`, `curator`, `memory_consolidation`. `search_summary` powers the optional summary in the
`SearchSessions` tool (explicit `summarize: true`); when unconfigured, search still returns hits
with a summary note. Each task block accepts only these fields (unknown
fields and unknown task tables fail config load):

| Field | Meaning |
| --- | --- |
| `provider` | Provider id; `auto` or blank follows the main provider |
| `model` | Model id; blank follows the main model |
| `base_url` | Optional endpoint override (reuses the provider's auth/key settings and egress rules; loopback/private URLs get local egress) |
| `effort` | Optional reasoning effort override |
| `fallback_chain` | Ordered fallback routes (`[[auxiliary.<task>.fallback_chain]]` with `provider`, `model`, optional `base_url`/`effort`) |
| `fallback_to_main` | Fall back to the main model after the chain (default `true`; set `false` to stop after configured fallbacks) |

A non-`auto` provider, a model or a `base_url` pins the route; pinned fields travel as a unit and
omitted fields fill from `[model]`. With no pin (or `provider = "auto"` and blank placeholders) the
task follows the main model; an effort-only block stays on the auto route with its effort override.
`[compaction].model` remains a summary-specific primary behind a pinned `[auxiliary.compression]`
route and ahead of the auto route; `[[auxiliary.compression.fallback_chain]]` entries are tried
next, then the main/session model when `fallback_to_main` is true. Layers merge per task and per set
field (fallback chains replace as a list); managed wins wholesale.

```toml
[auxiliary.compression]
provider = "local"
model = "small-summarizer"
effort = "low"
fallback_to_main = true

[[auxiliary.compression.fallback_chain]]
provider = "aux2"
model = "backup-summarizer"

[auxiliary.title]
provider = "auto"   # use the main model for the title call

[auxiliary.vision]
base_url = "http://127.0.0.1:8080/v1"
```

An explicit `[auxiliary.title]` block enables one model-generated title for the first real prompt
(fail-open; title candidates follow the route → `fallback_chain` → optional main model ladder).
Auxiliary calls are observer-only: they never fire main-loop `[[hooks]]`; SDK subscribers receive
ephemeral `pre_auxiliary_call` / `post_auxiliary_call` events (`error_type` is `provider_error`,
`credential_pool_exhausted`, or `stream_stalled`).
See [Providers](../guides/providers.md) and [Events](events.md).

## `[loop_control]`

| Field | Default | Meaning |
| --- | --- | --- |
| `max_steps` | `16` | Maximum logical steps per turn |
| `retry_max_retries` | `4` | Model-call retries |
| `retry_base_delay_ms` | `500` | Base retry delay |
| `retry_max_delay_ms` | `8000` | Max retry delay |
| `retry_jitter` | `true` | Retry jitter |
| `stall_guard` | `true` | Stall guard enabled |
| `stall_cap` | `2` | Stall nudges per turn |
| `repeat_breaker` | `true` | Repeat breaker enabled |
| `repeat_reminder_cap` | `2` | Repeat streak reminder threshold |
| `repeat_hard_cap` | `4` | Repeat streak hard stop |
| `text_loop_breaker` | `true` | Text-loop detector enabled |
| `text_loop_window` | `8` | N-gram window |
| `text_loop_reminder_cap` | `1` | Text-loop reminder threshold |
| `text_loop_hard_cap` | `2` | Text-loop hard stop |
| `max_output_tokens` | `32000` | Per-turn output token cap |

Env: `OMNICODE_MAX_STEPS`, `OMNICODE_RETRY_*`, `OMNICODE_STALL_*`, `OMNICODE_REPEAT_*`,
`OMNICODE_TEXT_LOOP_*`, `OMNICODE_MAX_OUTPUT_TOKENS`.

## `[providers.<id>]`

| Field | Default | Meaning |
| --- | --- | --- |
| `base_url` | preset | Endpoint base URL |
| `auth` | `api_key` | `api_key`, `bearer`, `custom_header`, `none` |
| `header` | none | Header name for `custom_header` |
| `api_key_env` | preset | Environment variable for the key |
| `api_key_envs` | `[]` | Additional env variables for an ordered key pool (values may be comma/newline lists; tried after `api_key_env`) |
| `models` | `[]` | Known model ids |
| `wire` | inferred | `openai-chat`, `openai-responses`, `anthropic`, `google-genai`, `vertex-ai` |
| `allow_private_network` | `false` | Allow loopback/private targets and plain HTTP |
| `source_url` | none | Registry URL imported from |
| `custom_headers` | `{}` | Extra provider request headers (lowest precedence; auth wins) |

Base URLs must be valid `http(s)` without embedded credentials; public plain `http` is rejected unless `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP=1`.

## `[agents]`

| Field | Meaning |
| --- | --- |
| `extra_agent_dirs` | Extra directories scanned for agent Markdown files |

Env: `OMNICODE_EXTRA_AGENT_DIRS`.

## `[secondary_model]`

| Field | Meaning |
| --- | --- |
| `default_model` | Default alias for secondary-model routing |
| `models.<alias>` | `{ provider, model, effort? }` entries |

## `[subagent]`

| Field | Default |
| --- | --- |
| `timeout_ms` | `7200000` |
| `max_concurrent_children` | `10` |
| `max_spawn_depth` | `1` |
| `orchestrator_enabled` | `true` |
| `auto_resume` | `false` |

Env: `OMNICODE_SUBAGENT_TIMEOUT_MS`, `OMNICODE_SUBAGENT_MAX_CONCURRENT_CHILDREN`,
`OMNICODE_SUBAGENT_MAX_SPAWN_DEPTH`, `OMNICODE_SUBAGENT_ORCHESTRATOR_ENABLED`,
`OMNICODE_SUBAGENT_AUTO_RESUME`.

## `[swarm]`

| Field | Default |
| --- | --- |
| `timeout_ms` | `7200000` |
| `max_concurrency` | none |

Env: `OMNICODE_SWARM_TIMEOUT_MS`, `OMNICODE_AGENT_SWARM_MAX_CONCURRENCY`.

## `[background]`

| Field | Default | Meaning |
| --- | --- | --- |
| `max_running_tasks` | none | Concurrent background task cap |
| `keep_alive_on_exit` | `false` | Keep background tasks alive on exit |
| `bash_auto_background_on_timeout` | `true` | Move timed-out Bash to background |
| `bash_task_timeout_s` | `600` | Background Bash timeout (0 = none) |
| `print_background_mode` | `exit` | Print mode: `exit`, `drain`, `steer` |
| `print_wait_ceiling_s` | `2147483` | Print mode wait ceiling |
| `print_max_turns` | `100000` | Print mode max triggered turns |

Env: `OMNICODE_BACKGROUND_*`.

## `[cron]`

| Field | Default |
| --- | --- |
| `disabled` | `false` |
| `timeout_s` | `600` |
| `grace_minutes` | none |
| `catch_up_missed` | `true` |
| `no_jitter` | `false` |
| `no_stale` | `false` |
| `timezone` | none (system local) |

Env: `OMNICODE_DISABLE_CRON`, `OMNICODE_CRON_TIMEOUT`, `OMNICODE_CRON_GRACE_MINUTES`,
`OMNICODE_CRON_CATCH_UP_MISSED`, `OMNICODE_CRON_NO_JITTER`, `OMNICODE_CRON_NO_STALE`,
`OMNICODE_CRON_TIMEZONE`.

## `[automation]`

| Field | Default |
| --- | --- |
| `enabled` | `true` |
| `timezone` | none |
| `max_parallel_jobs` | `4` |

Env: `OMNICODE_AUTOMATIONS_ENABLED`, `OMNICODE_CRON_MAX_PARALLEL_JOBS`.

## `[memory]`

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Memory enabled (also requires `[experimental] memory`) |
| `dir` | `<home>/memory` | Store directory (`~/` expands to HOME) |
| `max_content_chars` (alias `maxContentChars`) | `4000` | Content cap (1..=100000) |

Env: `OMNICODE_MEMORY_ENABLED`, `OMNICODE_MEMORY_DIR`, `OMNICODE_MEMORY_MAX_CONTENT_CHARS`.

## `[plugins]`

| Field | Meaning |
| --- | --- |
| `enabled` | Allow-list of plugin ids; when non-empty only these are enabled |
| `disabled` | Plugin ids always disabled (wins over `enabled`) |

See [Plugins](../guides/plugins.md) for manifests and management. Daemon settings
(`[daemon]`: host, port, socket, allowlists, limits, debug) are in [Daemon reference](daemon.md).

## `[workspace]`

| Field | Meaning |
| --- | --- |
| `additional_dirs` | Extra directories allowed by path policy and listed in prompt context |

Project-local additions live in `<workspace>/.omnicode/local.toml` under the same
`[workspace] additional_dirs` key and are remembered by `/add-dir <path>`; both sources combine and
dedupe. Hard-deny and sensitive-file rules still apply inside additional roots.

## `[experimental]`

| Field | Default | Meaning |
| --- | --- | --- |
| `memory` | `true` | Memory feature gate |
| `file_restore` | `false` | Enable history-backed `RestoreFile` and `/restore` |

Env: `OMNICODE_EXPERIMENTAL_MEMORY`, `OMNICODE_EXPERIMENTAL_FILE_RESTORE`.

## `[[hooks]]`

Array of hook rules, each with exactly six fields: `event`, `matcher`, `command`, `timeout`, `cwd`,
`env`. See [Hooks](../guides/hooks.md) for events and semantics.
