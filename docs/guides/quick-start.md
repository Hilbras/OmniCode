---
title: Quick start
description: The shortest path from a fresh clone to a working OmniCode session.
---

# Quick start

## 1. Build

```bash
cargo build -p omnicode
```

## 2. Configure a provider

The fastest route is the TUI picker:

```bash
omnicode
# then type: /provider
```

Pick a provider, paste the API key, and choose a model. The entry is saved to
`~/.omnicode/config.toml` and the key to `~/.omnicode/credentials.json`.

If you already know the provider, edit `~/.omnicode/config.toml` directly:

```toml
[model]
provider = "anthropic"
model = "claude-sonnet-4-5"
effort = "medium"

[providers.anthropic]
base_url = "https://api.anthropic.com"
auth = "api_key"
api_key_env = "ANTHROPIC_API_KEY"
models = ["claude-sonnet-4-5"]
```

And export the key:

```bash
export ANTHROPIC_API_KEY="sk-ant-..."
```

## 3. Start a session

```bash
omnicode --cwd /path/to/project
```

Trust the folder when prompted. Type a message and press Enter.

## 4. Common first moves

| Goal | Do this |
| --- | --- |
| Change model | `/model` |
| Change effort | `/effort high` |
| Ask a read-only question | `/plan` toggles plan mode; or just ask |
| Stop a running turn | `Esc` or `Ctrl+C` |
| Queue a follow-up while busy | Just type and press Enter |
| Steer the running turn | Type, then `Ctrl+S` |
| Review background work | `/tasks` |
| Browse sessions | `/sessions` |
| Compact context | `/compact [instruction]` |
| Review memories | `/memory` |

## 5. Headless usage

```bash
# One prompt, new session
omnicode prompt "Explain the build layout"

# Continue a session
omnicode prompt "Now list the tests" --session s-...

# Choose a model for this run
omnicode prompt "Refactor this function" --model openai/gpt-5
```

## 6. Script the SDK

```bash
# Start the JSON-RPC 2.0 server on stdio
omnicode sdk serve

# Regenerate / drift-check the SDK contract
omnicode sdk schema --out specs/sdk --check
```

See [SDK](sdk.md) for the method list and Rust embedding examples.
