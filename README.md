# OmniCode

**The starting point for next-generation agents.**

OmniCode is a local-first agent runtime for software work. It pairs an
event-sourced agent engine with a terminal UI, a browser control surface, an
editor protocol, an SDK, and a read-only observability stack. Every session is
durable, every tool call is permissioned, and every surface talks through the
same typed client boundary.

[![npm](https://img.shields.io/npm/v/@hilbras/omnicode)](https://www.npmjs.com/package/@hilbras/omnicode)
[![docs](https://img.shields.io/badge/docs-english%20%7C%20中文-blue)](https://hilbras.github.io/omnicode/en/)
[![license](https://img.shields.io/badge/license-MIT-blue)](./LICENSE)
[![node](https://img.shields.io/badge/node-%3E%3D22.19-5fa04e)](./package.json)

- **Feature inventory:** [`FEATURES.md`](./FEATURES.md) — what exists, what is preview, and what is deliberately not built.
- **Roadmap:** [`ROADMAP.md`](./ROADMAP.md) — near-term, next, and later work.
- **Documentation:** [`docs/en/index.md`](./docs/en/index.md) · [`docs/zh/index.md`](./docs/zh/index.md).

## Why OmniCode

Most coding agents are a prompt loop wrapped around shell access. OmniCode is a
runtime:

| Principle | What it means in practice |
|---|---|
| **Local-first** | Sessions, memory, skills, MCP configuration, and provider credentials live on your machine. The web UI is served by a loopback daemon with a bearer token and DNS-rebinding checks. |
| **Event-sourced** | A session is an append-only `wire.jsonl`. Restore, replay, fork, undo, audit, and the visualizer all consume the same durable event stream. |
| **Permissioned by construction** | Read-only tools are safe by default; mutating tools, shell commands, plan exits, and sensitive paths pass through an explicit policy chain with session memory. |
| **Multi-surface, one contract** | CLI/TUI, web, ACP editors, the SDK, and the read-only inspector share one API/client contract instead of reimplementing agent behavior. |
| **Honest about capability** | Unsupported daemon operations return typed errors instead of silently succeeding. Tool output, memory retrieval, and replay gaps report partial coverage. |
| **Composable** | Features, tools, providers, skills, hooks, plugins, and agent profiles are explicit seams with import-time registration and profile allowlists. |

## Architecture at a glance

```text
┌──────────────────────────── surfaces ────────────────────────────┐
│  CLI / TUI      Web UI        ACP editors      Inspector / Vis   │
└───────┬───────────┬───────────────┬──────────────────┬───────────┘
        │           │               │                  │
        ▼           ▼               ▼                  ▼
   @hilbras/omnicode-api  ──►  SDK / client-contract  ──►  REST + WS
        │                                             (loopback daemon)
        ▼
   @hilbras/omnicode-core   (facade over base + engine)
        │
        ▼
   engine ──► sessions · agent loop · tools · permissions · MCP · memory
        │
        ▼
   leaves ──► base · auth · kaos · llm · minidb · telemetry · transcript · tui
```

Package direction is enforced by `scripts/check-kernel-layering.mjs` and
`scripts/check-app-layering.mjs`, not by convention. See
[architecture](./docs/en/architecture/omnicode-architecture.md).

## Install

Requires **Node.js >= 22.19**. The published package is
[`@hilbras/omnicode`](https://www.npmjs.com/package/@hilbras/omnicode).

```bash
npm install -g @hilbras/omnicode
# or
pnpm add -g @hilbras/omnicode
```

Windows: install [Git for Windows](https://gitforwindows.org/) first; OmniCode
uses Git Bash as its shell. Set `OMNICODE_SHELL_PATH` if Bash is not in the
default location.

Install scripts and package-manager alternatives are in
[Getting started](./docs/en/guides/getting-started.md).

## Quick start

```bash
cd your-project
omnicode
```

On first launch, run `/login` and choose the managed OmniCode account or a
platform API key. Then ask for real work:

```text
Map this repository, identify the riskiest untested path, and write the test.
```

Headless and scripted use:

```bash
# one prompt, plain text
omnicode -p "Summarize the architecture of this repository."

# newline-delimited JSON events
omnicode -p "List changed files." --output-format stream-json

# validate the final answer against JSON Schema
omnicode -p "Extract the name: my name is Hassan." --json-schema name.schema.json
```

Open the browser control surface:

```bash
omnicode web                 # loopback + bearer token
omnicode web --port 58627
omnicode rc                  # expose through Remote Control
```

## What is in the runtime

| Area | Highlights |
|---|---|
| **Agent loop** | Streaming turns, retries, compaction, microcompaction, context budgets, goal continuation, stall detection, completion gate, step-level usage. |
| **Subagents** | Built-in `agent`, `coder`, `explore`, and `plan` profiles; isolated context windows; parallel dispatch; team and swarm coordination. |
| **Tools** | Filesystem read/write/edit/patch, ripgrep search, glob, shell, web search/fetch, notebooks, LSP, worktrees, task board, cron, goals, records, workflows, browser/computer control, user questions. |
| **Permissions** | `manual`, `auto`, and `yolo` modes; policy chain; per-session approvals; sensitive-path and git-control guards; approval floors and liveness watchdog. |
| **MCP** | stdio/HTTP/SSE transports, OAuth discovery/registration/token refresh, private-network admission, per-session grants, conformance-tested client. |
| **Memory** | Provenance, trust, sensitivity, legal hold, history pre-images, lexical retrieval with honest partial-coverage reporting, explicit search and opt-in injection. |
| **Providers** | OpenAI Chat Completions, OpenAI Responses, Anthropic Messages, Google GenAI/Vertex, plus OpenAI-compatible endpoints; fail-closed insecure HTTP rules. |
| **Persistence** | Durable sessions, append-only wire, minidb store, transcript projections, session export/import/migration. |
| **Surfaces** | CLI/TUI, web daemon + Vue shell, ACP host, SDK, read-only inspector, session visualizer, mobile preview. |

The complete matrix, including preview and deferred areas, is
[`FEATURES.md`](./FEATURES.md).

## Providers

Use `/provider` in the TUI or the non-interactive CLI:

```bash
omnicode provider add-builtin anthropic
omnicode provider list
omnicode auth status
```

Built-in vendor presets include Anthropic, OpenAI, Google Gemini, xAI, Groq,
Qwen, MiniMax, DeepSeek, Mistral, OpenRouter, Cline, NVIDIA, Hugging Face, and
other OpenAI-compatible gateways. Configuration, credentials, and endpoint
rules are documented in
[Providers and models](./docs/en/configuration/providers.md).

## Repository layout

| Path | Role |
|---|---|
| `apps/omnicode-cli` | Published CLI and terminal UI. |
| `apps/omnicode-web` | Vue web shell for the daemon. |
| `apps/omnicode-vis` | Read-only session visualizer daemon and web app. |
| `apps/omnicode-inspect` | Read-only inspector over `/api/v1/debug` channels. |
| `packages/engine` | Agent loop, sessions, tools, permissions, MCP, memory context, features. |
| `packages/Tools` | Built-in tool implementations. |
| `packages/memory` | Trust-gated persistent memory. |
| `packages/llm` | Provider kernel and protocol wires. |
| `packages/SDK`, `packages/API`, `packages/ACP` | Public SDK, daemon API, and ACP host. |
| `packages/app-*` | Shared Vue UI, composer, markdown, i18n, client, and component packages. |
| `packages/base`, `auth`, `Kaos`, `minidb`, `rpc`, `server`, `telemetry`, `transcript`, `tui` | Kernel, transport, persistence, and terminal foundations. |
| `scripts/` | Guards, generators, docs builder, preflight, and the project health check. |

## Development

```bash
pnpm install
pnpm dev:cli          # run the CLI from this checkout
pnpm build:cli        # build the published CLI bundle
pnpm typecheck        # every package
pnpm test             # every package's suite
pnpm check:guards     # architecture, deps, docs, generated freshness, tests, skills
pnpm check:project    # repository health summary
pnpm preflight        # the local delivery gate
```

Host note: Turbo’s default parallel spawn can fail on constrained Linux hosts;
`TURBO_CONCURRENCY=1 pnpm typecheck` runs the same 39-package graph reliably.
Boot-heavy suites (server/API/ACP/CLI) should run with `--maxWorkers=1`, and on
hosts with exhausted inotify quotas inside
`unshare -U --map-user=$(id -u) --map-group=$(id -g)`.

Read [`AGENTS.md`](./AGENTS.md) before changing the kernel. It owns the hard
laws: layering, feature and tool registration, generated files, guards, test
reachability, security invariants, and review rules.

## Documentation

| Start here | For |
|---|---|
| [English manual](./docs/en/index.md) | Install, sessions, interaction, memory, providers, tools, ACP, web, customization, architecture. |
| [中文手册](./docs/zh/index.md) | Chinese mirror; English is the source of truth. |
| [CLI README](./apps/omnicode-cli/README.md) | npm-facing install and command reference. |
| [API wire contract](./packages/API/docs/wire-contract.md) | Generated client boundary: services, methods, events. |
| [Release process](./docs/release.md) | Versioning, changesets, artifacts, and publish gates. |
| [Plans](./docs/plans/) | Dated design and remediation records. |

## Security

- The web daemon binds loopback by default, requires a bearer token, validates
  `Host`/`Origin`, and refuses non-loopback binds without TLS or an explicit
  insecure flag.
- Provider endpoints, MCP endpoints, OAuth redirects, and redirect targets pass
  shared endpoint admission; private and link-local addresses are denied unless
  explicitly allowed.
- Writes go through a capability-checked secure-write path on supported
  backends; unsupported platforms return a typed result instead of a silent
  fallback.
- Secrets are redacted from logs, telemetry, errors, tool output, and exported
  bundles.

Report vulnerabilities as described in [`SECURITY.md`](./SECURITY.md).

## Status

OmniCode is under active development. The runtime, CLI, web daemon, SDK, ACP
host, and inspector are usable; the web renderer migration and mobile surface
remain in progress. See [`ROADMAP.md`](./ROADMAP.md) for the current boundary
between shipped, preview, and planned work.

## License

MIT. See [`LICENSE`](./LICENSE).