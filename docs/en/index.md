# OmniCode manual

OmniCode is a local-first agent runtime for software work: an event-sourced
engine, a terminal UI, a browser control surface, an editor protocol, an SDK,
and read-only observability tools over the same durable sessions.

This manual documents the current product. English is the source of truth; the
Chinese mirror lives under [`docs/zh`](../zh/index.md). For the feature/status
matrix see [`FEATURES.md`](../../FEATURES.md), and for sequencing see
[`ROADMAP.md`](../../ROADMAP.md).

## Start here

| Page | What it covers |
|---|---|
| [Getting started](guides/getting-started.md) | Install, authenticate, first task, headless mode, upgrades. |
| [Sessions](guides/sessions.md) | Resume, fork, undo, export, apply, storage layout. |
| [Interaction](guides/interaction.md) | Approvals, questions, steering, queues, plan mode, interruption. |
| [Memory](guides/memory.md) | Trust, provenance, retrieval, saving, forgetting, legal hold. |
| [Use cases](guides/use-cases.md) | Practical workflows for coding, review, investigation, and automation. |
| [IDEs and ACP](guides/ides.md) | Drive OmniCode from an editor over the Agent Client Protocol. |
| [Web and remote control](guides/web.md) | Run the daemon, open the web UI, expose it safely. |
| [Remote control](guides/remote-control.md) | Pair another device through the relay. |
| [Migration](guides/migration.md) | Import sessions, skills, and MCP servers from other agents. |
| [Migration to V4 auth](guides/migration-v4.md) | Move older authentication configuration forward. |

## Configuration

| Page | What it covers |
|---|---|
| [Providers and models](configuration/providers.md) | Protocol types, managed login, API keys, custom registries, endpoint rules. |
| [Config files](configuration/config-files.md) | `config.toml`, project overrides, model and tool settings. |
| [Environment variables](configuration/env-vars.md) | Runtime variables, homes, provider credentials, feature flags. |
| [Authentication](configuration/authentication.md) | Managed OAuth, API keys, credential storage, status and logout. |
| [Data locations](configuration/data-locations.md) | Home directory, sessions, memory, logs, indexes, caches. |
| [Overrides](configuration/overrides.md) | Layer and precedence rules for project and environment config. |

## Reference

| Page | What it covers |
|---|---|
| [CLI reference](reference/omnicode.md) | Commands, flags, exit behavior, web/ACP/import/export. |
| [Slash commands](reference/slash-commands.md) | In-session commands and their availability. |
| [Keyboard](reference/keyboard.md) | TUI shortcuts and editing keys. |
| [Tools](reference/tools.md) | Built-in tools, approval defaults, parameters, platform limits. |
| [Server API](reference/server-api.md) | Daemon routes and the generated wire contract. |
| [ACP](reference/omnicode-acp.md) | Protocol methods, sessions, prompts, config, terminal bridge. |

## Customization

| Page | What it covers |
|---|---|
| [Agents](customization/agents.md) | Profiles, subagents, tool allowlists, custom agent files. |
| [Skills](customization/skills.md) | Skill roots, precedence, formats, activation. |
| [Hooks](customization/hooks.md) | Lifecycle events, gating, failure behavior. |
| [MCP](customization/mcp.md) | Server config, transports, OAuth, grants, private networks. |
| [Plugins](customization/plugins.md) | Marketplace manifests, sources, installation, safety. |
| [Data sources](customization/datasource.md) | External data seams and provenance. |
| [Themes](customization/themes.md) | Theme selection, tokens, and custom themes. |

## Architecture

| Page | What it covers |
|---|---|
| [Architecture](architecture/omnicode-architecture.md) | Package layering, runtime seams, event sourcing, surfaces. |
| [Client surfaces](architecture/client-surfaces.md) | CLI, web, inspector, visualizer, SDK, ACP boundaries. |
| [Computer control](architecture/computer-control.md) | Screen/input tools, backends, permissions, platform limits. |
| [Browser control](architecture/browser-control.md) | Browser references, screenshots, page interaction. |
| [Goal verification](architecture/goal-verification.md) | Goal state, continuation, completion checking. |
| [Completion gate](architecture/completion-gate.md) | Why “done” requires verification. |
| [Run supervisor](architecture/run-supervisor.md) | Long-running autonomous work and recovery. |
| [Mobile inventory](architecture/mobile-old-inventory.md) | Historical mobile design inventory; mobile is deferred. |
| [Plugin marketplace audit](architecture/plugin-marketplace-audit.md) | Marketplace threat model and audit record. |

## Quality

| Page | What it covers |
|---|---|
| [E2E test plan](quality/e2e-test-plan.md) | End-to-end coverage and release checks. |
| [Memory recall evaluation](quality/memory-recall-evaluation.md) | Retrieval budgets and evaluation baseline. |

## Repository references

- [Feature inventory](../../FEATURES.md)
- [Roadmap](../../ROADMAP.md)
- [Agent and contributor guide](../../AGENTS.md)
- [Release process](../release.md)
- [API wire contract](../../packages/API/docs/wire-contract.md)
