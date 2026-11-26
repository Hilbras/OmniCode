# Providers and models

> **Status:** current · **Last reviewed:** 2026-11-26 · **Audience:** OmniCode users, operators, and contributors  
> English is the canonical source. Start at the [manual index](../index.md); see also the [feature inventory](../../../FEATURES.md) and [roadmap](../../../ROADMAP.md).

Omnicode CLI supports connecting to multiple LLM platforms simultaneously: one-click login via the Omnicode managed service, connecting Claude with an Anthropic API key, or connecting third-party inference services via the OpenAI-compatible protocol. Each provider corresponds to a specific API protocol; models are declared on top of providers with their own name, context length, and capabilities. This page explains how to configure each type of provider in `config.toml`.

## Supported provider types

The `type` field in the `providers` table determines which protocol implementation to use:

| Type | Protocol | Typical use |
| --- | --- | --- |
| [`omnicode`](#omnicode) | OpenAI-compatible | Omnicode managed service, Omnicode Platform API key |
| [`anthropic`](#anthropic) | Anthropic Messages | Claude model family |
| [`openai`](#openai) | OpenAI Chat Completions | OpenAI and compatible services, DeepSeek, Qwen, etc. |
| [`openai_responses`](#openai_responses) | OpenAI Responses API | OpenAI's newer Responses interface |
| [`google-genai`](#google-genai) | Google GenAI | Gemini API |
| [`vertexai`](#vertexai) | Google GenAI on Vertex | Google Cloud Vertex AI |

All providers communicate with models in streaming mode by default. Capabilities such as thinking, vision, and tool use are matched automatically by model name prefix, so you typically do not need to declare them manually.

**Endpoint rules**: `base_url` must be `http(s)` and must not embed a username or password — put the key in `api_key` / `api_key_env` instead, so it never lands in the config file, a backup, or a debug dump. Plain `http://` is accepted only for hosts the key cannot leave the local link on, because a plaintext request header exposes the credential to anyone watching the network: `localhost` and `*.localhost`, any `*.local` (mDNS) name, `127.0.0.0/8`, `::1`, `0.0.0.0`, `::`, the private ranges `10.0.0.0/8`, `172.16.0.0/12`, `192.168.0.0/16`, `169.254.0.0/16`, and the IPv6 ranges `fc00::/7` and `fe80::/10`. A gateway on a public host must use `https`; if a public host genuinely serves only plaintext and you accept the exposure, set `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP=1` to restore the old behavior for that run.

**Credential priority**: `api_key` or `api_key_env` (mutually exclusive alternatives — set exactly one) > `[providers.<name>.env]` sub-table key (only when neither is present) > if all are absent, startup fails with an error. Except for the explicitly declared `api_key_env`, the CLI does not fall back to shell environment variables for credentials. See [Config overrides: provider credentials](./overrides.md#provider-credentials).

## `/provider` — interactive provider management

Prefer not to edit TOML by hand? Type `/provider` in the TUI to open the **provider manager**, where you can interactively add or remove providers.

![The /provider provider manager](../../media/provider-manager.jpg)

The manager displays providers as a list of entries grouped by source. Navigation:

- ↑/↓ to move the cursor, ←/→ to page
- `e` to replace the API key saved for the current provider, then `Enter` to confirm — the key is never shown on screen, and the provider's models are refreshed with it
- `d` to delete the current provider (with `[y/N]` confirmation)
- Press Enter on the `[ Add New Platform ]` row to add a new provider

Entries that authenticate with an account rather than an API key — OAuth platforms from `/login` — refuse the edit and point you at `/login` instead. Their credential comes from the login session, so a key you typed here would be overwritten the next time the session refreshes. Omnicode Platform entries do hold a real API key, so their key is editable here exactly like any other provider's.

Two paths when adding:

- **Known third-party provider**: fetches the model catalog from [models.dev](https://models.dev/), select a provider → enter an API key → select a default model. Vendors whose protocol the catalog does not declare (e.g. xai, openrouter, and other vendor-specific SDKs) are imported as OpenAI-compatible with a "guessed" note; when the catalog provides no usable endpoint, a base URL prompt appears first; proprietary protocols (Amazon Bedrock, Cohere) and unrecognized explicit protocols are refused. Deprecated and alpha-status models are excluded from the import list. If the public catalog is unreachable, the CLI falls back to a built-in snapshot of the catalog, so the import still works offline or in blocked networks
- **Custom registry (api.json)**: paste a custom registry URL and, for private registries, a Bearer token; the CLI automatically creates the `providers` / `models` entries. When a registry entry declares the `env` field (the name of the environment variable holding the API key), the CLI prints it as a hint — set `api_key_env` in `config.toml` yourself to use it. The binding is never automatic: the registry chooses both the variable name and the endpoint the credential is sent to, so it must not decide which of your secrets is read. For private registries the Bearer token itself is still stored as `source.apiKey` so the registry can be refetched on refresh. On later startup, providers from the same registry URL are refreshed together, so upstream provider additions, removals, and model metadata changes are synced.

::: warning
Omnicode OAuth managed accounts logged in via `/login` do not appear in `/provider`. Use `/login` and `/logout` to manage them.
:::

The same operations are also available in non-interactive environments via the shell command: [`omnicode provider`](../reference/omnicode.md#omnicode-provider).

## Built-in providers

The `/provider` manager's "known third-party provider" path fetches a public catalog and adapts it, which works for vendors the catalog describes. For the vendors below, the CLI ships the endpoint, protocol, and key prefix as data, so you can add one by id without the catalog being reachable:

```sh
omnicode provider add-builtin <providerId>
```

This writes a complete provider entry for you — protocol, `base_url`, and the API key you pass with `--api-key` (or `--api-key-env`) — then refreshes its model list. Afterwards it is an ordinary provider: edit it, re-key it, or delete it like any other.

| Id | Name | Protocol | Key prefix | What it serves |
| --- | --- | --- | --- | --- |
| `cline` | Cline | OpenAI-compatible | — | One key for Anthropic, OpenAI, Google and more |
| `openrouter` | OpenRouter | OpenAI-compatible | — | One key for 400+ models across many providers |
| `opencode-zen` | OpenCode Zen | OpenAI-compatible | — | Curated models tested by the OpenCode team |
| `opencode-go` | OpenCode Go | OpenAI-compatible | — | OpenCode Zen models on the Go plan |
| `nvidia` | NVIDIA | OpenAI-compatible | `nvapi-` | NVIDIA-hosted open models, free developer tier |
| `nara` | NaraRouter | OpenAI-compatible | `sk-nry-` | Affordable multi-model gateway |
| `tokenharbor` | Token Harbor | OpenAI-compatible | `thk_live_` | One universal key for many AI providers |
| `openai` | OpenAI | OpenAI-compatible | `sk-` | GPT, o-series and Codex models |
| `anthropic` | Anthropic | Anthropic Messages | `sk-ant-` | Claude models |
| `gemini` | Google Gemini | Google GenAI | `AIza` | Gemini models |
| `grok` | xAI Grok | OpenAI-compatible | `xai-` | Grok models |
| `groq` | Groq | OpenAI-compatible | `gsk_` | Fast open models on Groq hardware |
| `qwen` | Qwen | OpenAI-compatible | `sk-` | Alibaba Qwen models |
| `minimax` | MiniMax | OpenAI-compatible | — | MiniMax models |
| `deepseek` | DeepSeek | OpenAI-compatible | `sk-` | DeepSeek chat and reasoning models |
| `mistral` | Mistral | OpenAI-compatible | — | Mistral and Magistral models |
| `huggingface` | Hugging Face | OpenAI-compatible | `hf_` | Open models via the Hugging Face router |

The key prefix is a hint shown at the prompt, not a validation rule — vendors change prefixes without notice, and rejecting a working key would be worse than showing no hint.

Three entries carry more than the table shows. `anthropic` and `gemini` do not accept a `Bearer` header, so their model discovery sends the `x-api-key` and `x-goog-api-key` forms instead; a `Bearer` there returns a 401 that looks identical to a bad key. `opencode-zen` lists Claude models on an OpenAI-compatible `/models` route but serves them over the Anthropic Messages API, so the entry pins `claude-*` to that protocol — without the pin those models list successfully and then fail on first use. (Importing the vendor from the models.dev catalog does not recover this: that catalog records no per-model protocol for OpenCode.)

### OpenCode's free tier

`opencode-zen` and `opencode-go` also publish a free tier. Those models need neither your key nor an account, but they are not served from the paid route: they live at `https://opencode.ai/inference/v1`, and the gateway only answers requests that present OpenCode's own client shape. Omnicode does that for you, so `provider add-builtin opencode-zen` lists the free models (currently ids ending in `-free`, plus `big-pickle`) alongside the paid ones and they work immediately — no extra service to run.

Each free model is written as its own alias carrying the free endpoint, the literal credential that tier expects, and a `free_tier` marker. That marker is what makes the request carry the client headers; it is also why these aliases survive a model refresh.

Be aware of what "carries the client shape" means in practice: to pass the gate, a free-tier request also ships the two placeholder tool definitions that tier expects (`read` and `shell`), preceded by a system line telling the model they do nothing. Omnicode renames any of its own tools that share those names, and never executes the placeholders — but the request is not a plain OpenAI-shaped call. Two more things follow from how the tier meters itself: a session is reused for a couple of hours before a new one is minted, and the upstream quota is counted per session, so heavy use can still be rate-limited. There is no key to enter for these models, and `add-builtin` still needs one for the paid half of the catalog.

For how a key reaches any of these endpoints, see [Authentication and credentials](./authentication.md).

## `omnicode`

For connecting to Hilbras's OpenAI-compatible interface, including the Omnicode managed service and Omnicode Platform API keys.

- Default `base_url`: `https://api.hilbras.ai/v1`
- Credential key names: `OMNICODE_API_KEY`, `OMNICODE_BASE_URL`
- Additional capability: supports video upload

```toml
[providers.omnicode]
type = "omnicode"
base_url = "https://api.hilbras.ai/v1"
api_key = "sk-xxxxx"
```

> When using the Omnicode managed service, running `/login` automatically configures `base_url` and credentials, so no manual setup is needed.

## `anthropic`

For connecting to the Claude API. Standard Claude models automatically enable vision, tool use, and Thinking (where supported); custom or uncovered models need `capabilities` declared explicitly on `[models.<alias>]`.

- Default `base_url`: follows Anthropic SDK default
- Credential key names: `ANTHROPIC_API_KEY`, `ANTHROPIC_BASE_URL`
- Default `max_tokens`: inferred per model. To override, set `max_output_size` on the model alias

```toml
[providers.anthropic]
type = "anthropic"
api_key = "sk-ant-xxxxx"

[models."claude-opus-4-7"]
provider = "anthropic"
model = "claude-opus-4-7"
max_context_size = 200000
# max_output_size = 32000  # optional; omit to use the model-inferred default
```

## `openai`

For connecting to the OpenAI Chat Completions protocol, as well as any third-party service compatible with that protocol (override `base_url` as needed).

Third-party reasoning models (DeepSeek, Qwen, One API, etc.) work out of the box: the CLI automatically handles the `reasoning_content` field and `reasoning_effort` injection. If your gateway returns reasoning content under a non-standard field name, set `reasoning_key` on the model alias to override.

- Default `base_url`: `https://api.openai.com/v1`
- Credential key names: `OPENAI_API_KEY`, `OPENAI_BASE_URL`

```toml
[providers.openai]
type = "openai"
base_url = "https://api.openai.com/v1"
api_key = "sk-xxxxx"
```

### Custom auth headers and anonymous access

This subsection covers where an `openai` provider puts the API key, and how to turn the credential off. By default the key travels as `Authorization: Bearer <key>`, which is what OpenAI itself expects. Local servers and third-party gateways often disagree: some read the key from a header you name, and some check nothing at all. The `auth_scheme` table selects between those cases.

- `kind = "bearer"` — send the API key as `Authorization: Bearer <key>`, the default behavior; name it explicitly when you want the intent written down in the config
- `kind = "custom-header"` — send the API key in the header named by `header`, and send no `Authorization` header
- `kind = "none"` — send no credential at all, for a local or self-hosted server that does not check one

```toml
[providers.local-gateway]
type = "openai"
base_url = "http://localhost:8080/v1"

[providers.local-gateway.auth_scheme]
kind = "custom-header"
header = "x-api-key"
```

`api_key` or `api_key_env` still supplies the value that lands in that header — `auth_scheme` only changes where the credential goes, not what it is. A `custom-header` scheme without `header` is a configuration error.

`auth_scheme` also applies to the `anthropic` type, where it replaces the SDK's default `x-api-key` header the same way.

::: warning
`auth_scheme` applies to the `openai`, `openai_responses` and `anthropic` types only. Setting it on `google-genai` or `vertexai` fails with a configuration error instead of being silently ignored.
:::

## `openai_responses`

Corresponds to OpenAI's newer Responses API, always operating in streaming mode. Configuration is the same as `openai`, including [custom auth headers and anonymous access](#custom-auth-headers-and-anonymous-access).

- Default `base_url`: `https://api.openai.com/v1`
- Credential key names: `OPENAI_API_KEY`, `OPENAI_BASE_URL`

```toml
[providers.openai-responses]
type = "openai_responses"
base_url = "https://api.openai.com/v1"
api_key = "sk-xxxxx"
```

## `google-genai`

For connecting directly to the Google Gemini API. Thinking, vision, and multimodal capabilities are auto-detected by model name.

- Credential key name: `GOOGLE_API_KEY`

```toml
[providers.gemini]
type = "google-genai"
api_key = "xxxxx"
```

To route through a Gemini-compatible proxy or gateway, set `base_url` (or the `GOOGLE_GEMINI_BASE_URL` env var); when omitted, the SDK default `https://generativelanguage.googleapis.com` is used.

> Give the **host root only**. The Google GenAI SDK appends the API version and path itself (e.g. `/v1beta/models/<model>:generateContent`), so a trailing `/v1beta` would produce a doubled `/v1beta/v1beta/…`.

```toml
[providers.gemini]
type = "google-genai"
api_key = "xxxxx"
base_url = "https://your-gateway.example"
```

## `vertexai`

Shares the same implementation as `google-genai`; setting `type = "vertexai"` switches to the Vertex AI access path.

Authentication follows the standard Google Cloud ADC flow (`gcloud auth application-default login` or a `GOOGLE_APPLICATION_CREDENTIALS` service account JSON); this part is unrelated to Omnicode. **The project ID and region must be written in the `[providers.vertexai.env]` sub-table**. Simply `export GOOGLE_CLOUD_PROJECT` in the shell will not be read by the CLI.

```toml
[providers.vertexai]
type = "vertexai"

[providers.vertexai.env]
GOOGLE_CLOUD_PROJECT = "my-gcp-project"
GOOGLE_CLOUD_LOCATION = "us-central1"
```

```sh
gcloud auth application-default login   # one-time authentication
omnicode
```

To route Vertex requests through a custom (e.g. proxied) endpoint, set `base_url` (or the `GOOGLE_VERTEX_BASE_URL` env var); when omitted, the SDK default regional `*-aiplatform.googleapis.com` host is used. As with `google-genai`, give the host root only. The SDK appends `/v1beta1/publishers/google/models/…` itself.

## OAuth and credential injection

The Omnicode managed service uses OAuth rather than static API keys. After running `/login`, the built-in authentication toolchain automatically writes and refreshes credentials, so no manual configuration is needed in `config.toml` for this.

## Next steps

- [Configuration files](./config-files.md) — full field reference for the `providers` and `models` tables
- [Config overrides](./overrides.md) — credential resolution priority rules for providers
- [Environment variables](./env-vars.md) — credential key names per provider type
---

**Related:** [Manual index](../index.md) · [Features](../../../FEATURES.md) · [Roadmap](../../../ROADMAP.md) · [Repository](https://github.com/Hilbras/OmniCode)
