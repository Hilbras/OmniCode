---
title: Getting started
description: Install OmniCode, configure a provider, and run your first session.
---

# Getting started

This guide takes you from a fresh checkout to a working OmniCode session.

## Prerequisites

- **Rust `1.100.1`** — pinned by `rust-toolchain.toml` (edition 2024).
- **Linux** for the sandbox backends (`bwrap`, Landlock, seccomp-bpf); `bwrap` is preferred when
  installed, and `landlock`/`seccomp` can enforce without it on supported kernels. Without any
  backend, `auto` mode falls back to direct execution with a recorded reason.
- **Node `>= 26`** only for the web/docs workspace (`apps/web`, `apps/site`). The CLI and TUI do
  not need Node.

## Build

```bash
git clone https://github.com/Hilbras/OmniCode.git
cd OmniCode
cargo build -p omnicode
```

The binary is `target/debug/omnicode` (or your configured `CARGO_TARGET_DIR`). For a release build:

```bash
cargo build --release -p omnicode
```

## Check your environment

```bash
omnicode doctor
```

`doctor` prints the home directory, session count, whether the FTS5 index is active, the indexed
event count and the resolved config summary (`provider`, permission `mode`, `sandbox`).

## Choose a provider

You have three ways to configure a model provider:

1. **In the TUI** — run `omnicode` and type `/provider`. The picker lists 18 builtin presets
   (Anthropic, OpenAI, Gemini, Grok, Groq, Qwen, MiniMax, DeepSeek, Mistral, Hugging Face, Cline,
   OpenRouter, OpenCode Zen/Go, NVIDIA, NaraRouter, Token Harbor). Adding a provider stores the
   entry in `~/.omnicode/config.toml` and the API key in `~/.omnicode/credentials.json` (mode 0600).
2. **In config** — add a `[providers.<id>]` block to `~/.omnicode/config.toml`:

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

3. **Environment only** — export the preset's key variable (for example `ANTHROPIC_API_KEY`).
   Presets supply the base URL, wire protocol and auth style, so a key alone is enough.

Model aliases use `provider/model` (for example `anthropic/claude-sonnet-4-5`). The wire protocol
is inferred from the provider and base URL unless `wire` is set explicitly (`openai-chat`,
`openai-responses`, `anthropic`, `google-genai`).

## First session

```bash
omnicode
```

On first launch in a folder OmniCode shows the **trust gate**. Trust is remembered per folder in
`~/.omnicode/trust.json`. Trusting a folder activates project skills, project agents and project
configuration for that workspace.

Type a prompt and press **Enter**. The agent streams its response, may call tools (you approve
them according to the active permission mode), and records every event to the session wire log.

Useful first commands:

| Command | Purpose |
| --- | --- |
| `/provider` | Add or edit a provider and API key |
| `/model` | Switch the active model |
| `/permission` | Pick a permission mode (`manual`, `auto`, `yolo`) |
| `/help` | Keyboard shortcuts and slash commands |
| `/status` | Session and runtime status |
| `/exit` | Leave the TUI (also `Ctrl+C` twice or `Ctrl+D`) |

## Headless prompt

```bash
omnicode prompt "List the top-level crates and one line about each" --model anthropic/claude-sonnet-4-5
```

`prompt` runs one turn and prints assistant text, tool calls and results, then the final sequence
number. `--session <id>` continues an existing session; `--agent <profile>` binds a main-agent
profile for a new session. Background-task behavior in print mode is controlled by
`[background]` (`exit`, `drain`, `steer`).

## Verify your install

```bash
omnicode version
omnicode tools list
omnicode skills list --cwd .
omnicode session list
```

Next: [Quick start](quick-start.md) for the shortest path, or [Terminal UI](tui.md) for the full
interface.
