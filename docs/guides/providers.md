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
| `models` | Model ids known for this provider |
| `wire` | Optional explicit wire protocol |
| `allow_private_network` | Allow loopback/private targets and plain `http` (local servers) |
| `source_url` | Registry URL this provider was imported from |

## API keys

Keys are resolved in order from the provider's `api_key_env`, the preset's key variable, or the
local credential store at `~/.omnicode/credentials.json` (mode 0600). The TUI `/provider` flow
writes the key there.

Keys are injected only by the egress broker; tool children never receive provider keys from the
environment. `allow_private_network` is required for local model servers (loopback or private
addresses, plain HTTP).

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

## Reasoning effort

`effort` is `low`, `medium` or `high`. It is sent per request and can be changed with `/effort` or
`--model` per session. Prompt caching is enabled where the wire supports it (Anthropic
`cache_control`).
