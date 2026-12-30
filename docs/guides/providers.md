---
title: Providers & models
description: Configure model providers, wire protocols, API keys and model aliases.
---

# Providers & models

OmniCode talks to model providers through a single egress broker over rustls (no OpenSSL). Four
wire adapters are implemented:

| Wire | Used by |
| --- | --- |
| `openai-chat` | OpenAI Chat Completions, most OpenAI-compatible gateways |
| `openai-responses` | OpenAI Responses API |
| `anthropic` | Anthropic Messages |
| `google-genai` | Google GenAI streaming |

The wire is inferred from the provider id, base URL and model unless `wire` is set explicitly.

## Builtin presets

Presets supply the base URL, wire, auth style and API key environment variable:

| Id | Label | Base URL | Key variable |
| --- | --- | --- | --- |
| `anthropic` | Anthropic | `https://api.anthropic.com` | `ANTHROPIC_API_KEY` |
| `openai` | OpenAI | `https://api.openai.com/v1` | `OPENAI_API_KEY` |
| `gemini` | Google Gemini | `https://generativelanguage.googleapis.com/v1beta` | `GEMINI_API_KEY` |
| `grok` | xAI Grok | `https://api.x.ai/v1` | `XAI_API_KEY` |
| `groq` | Groq | `https://api.groq.com/openai/v1` | `GROQ_API_KEY` |
| `qwen` | Qwen | `https://dashscope-intl.aliyuncs.com/compatible-mode/v1` | `DASHSCOPE_API_KEY` |
| `minimax` | MiniMax | `https://api.minimax.io/v1` | `MINIMAX_API_KEY` |
| `deepseek` | DeepSeek | `https://api.deepseek.com` | `DEEPSEEK_API_KEY` |
| `mistral` | Mistral | `https://api.mistral.ai/v1` | `MISTRAL_API_KEY` |
| `huggingface` | Hugging Face | `https://router.huggingface.co/v1` | `HUGGINGFACE_API_KEY` |
| `cline` | Cline | `https://api.cline.bot/api/v1` | `CLINE_API_KEY` |
| `openrouter` | OpenRouter | `https://openrouter.ai/api/v1` | `OPENROUTER_API_KEY` |
| `opencode-zen` | OpenCode Zen | `https://opencode.ai/zen/v1` | `OPENCODE_API_KEY` |
| `opencode-go` | OpenCode Go | `https://opencode.ai/zen/go/v1` | `OPENCODE_API_KEY` |
| `nvidia` | NVIDIA | `https://integrate.api.nvidia.com/v1` | `NVIDIA_API_KEY` |
| `nara` | NaraRouter | `https://router.bynara.id/v1` | `NARA_API_KEY` |
| `tokenharbor` | Token Harbor | `https://tokenharbor.ai/v1` | `TOKENHARBOR_API_KEY` |

Some presets apply per-model protocol overrides (for example `claude-*` on OpenCode Zen uses the
Anthropic wire).

## Configuring a provider

```toml
[model]
provider = "anthropic"
model = "claude-sonnet-4-5"
effort = "medium"
# Optional: explicit context window in tokens (0 = discover from catalog)
context_window = 200000

[providers.anthropic]
base_url = "https://api.anthropic.com"
auth = "api_key"            # api_key | bearer | custom_header | none
api_key_env = "ANTHROPIC_API_KEY"
models = ["claude-sonnet-4-5", "claude-haiku-4-5"]
```

Provider entry fields:

| Field | Meaning |
| --- | --- |
| `base_url` | Endpoint base URL |
| `auth` | `api_key`, `bearer`, `custom_header`, `none` |
| `header` | Header name for `custom_header` auth |
| `api_key_env` | Environment variable holding the key |
| `api_key_envs` | Additional env vars for an ordered key pool (values may be comma/newline lists) |
| `models` | Model ids known for this provider |
| `wire` | Optional explicit wire protocol |
| `allow_private_network` | Allow loopback/private targets and plain `http` (local servers) |
| `source_url` | Registry URL this provider was imported from |

A `[policy]` `provider.use` statement can deny a provider for main, auxiliary and child resolution
(denied providers fail with `provider '<id>' is denied by configuration policy`). Legacy
`enabled_providers`/`disabled_providers` lists migrate into `provider.use` statements; see
[Configuration](../reference/configuration.md#policy).

## API keys

Keys are resolved in order from the provider's `api_key_env`, any `api_key_envs` list entries
(each variable may hold a comma/newline separated list), the preset's key variable, or the local
credential store at `~/.omnicode/credentials.json` (mode 0600; a provider can store one string or
an ordered string array). The TUI `/provider` flow writes the key there.

Multiple keys form a per-endpoint credential pool with round-robin selection per caller scope
(`aux:<task>`, `child:<id>`, `main`). On 429/5xx/auth failures keys rotate before any streamed
output; failed keys receive a per-key cooldown (provider `Retry-After` honored up to the in-call
cap), 429s get one bounded exponential backoff retry when no other key is healthy, and exhausted
pools return a typed `credential_pool_exhausted` error. Keys and key arrays are redacted from
config debug output, snapshots, observer errors and provider errors.

Streams run under an idle watchdog (`OMNICODE_STREAM_IDLE_TIMEOUT_MS`, default 120s): comment-only
keepalives do not extend it, and a stalled stream aborts with `stream_stalled` so fallback can
proceed. `Provider::probe_health(timeout_ms)` probes the models endpoint with a bounded timeout
and redacted errors.

Keys are injected only by the egress broker; tool children never receive provider keys from the
environment. `allow_private_network` is required for local model servers (loopback or private
addresses, plain HTTP).

## Managed OmniCode account

`omnicode login` (or `/login` in the TUI) signs in to the managed OmniCode account with the OAuth
2.0 device-code flow. The CLI prints the verification URL and user code to stderr and polls until
the browser approval completes; `Ctrl-C` cancels the login. `omnicode login --api-key <KEY>`
stores a platform API key instead of running the device flow. `--region mainland-cn` (default,
omnicode.com) or `--region global` (omnicode.ai) selects the endpoint pair; `OMNICODE_OAUTH_HOST`
(alias `OMNICODE_AUTH_HOST`) and `OMNICODE_BASE_URL` override the hosts, and a `<home>/region`
marker file supplies the install-channel default.

Login writes `[providers."managed:omnicode"]` with `auth = "bearer"`, `wire = "openai-chat"` and
the region's API base URL, and makes it the default `[model].provider` when none was chosen.
The OAuth token bundle lives in `<home>/credentials/omnicode.json` (mode 0600, atomic writes);
API-key logins live in `credentials.json` under `managed:omnicode`. Runtime resolution prefers a
stored API key, else loads the OAuth access token and refreshes it when within
`max(300s, 50% of expires_in)` of expiry. Tokens are never logged or exposed in errors.
`omnicode logout` (TUI `/logout` or `/disconnect`) clears the token, the API key, the provider
entry and resets the default provider. `omnicode_auth::ManagedAccount` also exposes
`fetch_userinfo()` (`/me`) and `fetch_usage()` (`/usages`) for managed quota/profile callers.

## Model aliases

A model alias is `provider/model` (for example `openai/gpt-5` or `anthropic/claude-sonnet-4-5`).
Without a provider prefix the configured `[model].provider` is used. `--model` on the CLI and
`/model` in the TUI set a per-session override.

## Secondary models

Subagents can route to a secondary model:

```toml
[secondary_model]
default_model = "fast"

[secondary_model.models.fast]
provider = "anthropic"
model = "claude-haiku-4-5"
effort = "low"
```

## Auxiliary model routes

Side calls can use a dedicated route per task (`compression`, `title`, `search_summary`, `vision`,
`curator`, `memory_consolidation`) under `[auxiliary.<task>]`:

```toml
[auxiliary.compression]
provider = "local"
model = "small-summarizer"
base_url = "http://127.0.0.1:8080/v1"
effort = "low"

[auxiliary.title]
provider = "auto"   # follow the main model
```

A non-`auto` provider, a model or a `base_url` pins the route as a unit; omitted fields fill from
`[model]`. Blocks with only placeholders / `provider = "auto"` follow the main model; an
effort-only block stays on the auto route with that effort. Endpoint overrides reuse the provider's
auth/key settings, and loopback/private override URLs get the local egress policy. `base_url`
pins for a new provider id without a configured entry/preset use no-auth mode.

`[auxiliary.compression]` is preferred for compaction summaries, then `[compaction].model`, then
the session model. Each task supports an ordered fallback ladder:

```toml
[auxiliary.compression]
provider = "local"
model = "small-summarizer"

[[auxiliary.compression.fallback_chain]]
provider = "openai"
model = "gpt-4.1-mini"

[auxiliary.title]
provider = "auto"
fallback_to_main = true   # default; set false to stop after configured fallbacks
```

Candidates run primary → `fallback_chain` entries in order → main model when `fallback_to_main` is
true; identical provider/model/base-url pairs are skipped. Pinned failures fall through to the next
candidate, and each attempt emits its own observer `pre/post_auxiliary_call` pair. An explicit
`[auxiliary.title]` block lets the first real prompt generate a short title with that route
(fail-open; absent block keeps the instant deterministic title).

Auxiliary calls never fire main-loop hooks; SDK subscribers observe ephemeral
`pre_auxiliary_call` / `post_auxiliary_call` events instead.

## Reasoning effort

`effort` is `low`, `medium` or `high`. It is sent per request and can be changed with `/effort` or
`--model` per session. Prompt caching is enabled where the wire supports it (Anthropic
`cache_control`).
