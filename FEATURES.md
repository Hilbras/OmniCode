# OmniCode feature inventory

Status of the shipped runtime as of **2026-11-26**. This is the source of truth
for “does this exist?” questions; the roadmap owns sequencing, and the manual
owns usage.

| Status | Meaning |
|---|---|
| **Stable** | Covered by the normal test graph and safe to rely on. |
| **Preview** | Works end to end but the surface or contract may still change. |
| **Experimental** | Opt-in, platform-limited, or still under active redesign. |
| **Deferred** | Designed or partially scaffolded, not part of the current product boundary. |

## Surfaces

| Surface | Status | What it provides |
|---|---|---|
| `omnicode` CLI / TUI | **Stable** | Interactive agent, session resume/fork/export, approvals, questions, plan/goal/swarm modes, provider manager, MCP manager, headless `-p`, stream-json, JSON Schema validation. |
| Local web daemon (`omnicode web`) | **Stable** | Loopback REST + WebSocket daemon, bearer token, Host/Origin admission, session/transcript/terminal/control routes, generated wire contract. |
| Web UI (`apps/omnicode-web`) | **Preview** | Vue shell over the shared `app-*` packages. The daemon and wire contract are stable; the full renderer migration is still in progress. |
| ACP host (`omnicode acp`) | **Stable** | Agent Client Protocol over stdio for editor integrations, sessions, prompts, config options, skills, approvals, and terminal reverse-RPC. |
| SDK (`@hilbras/omnicode-sdk`) | **Stable** | Programmatic harness, sessions, runtime bindings, prompts, skills, workspace APIs, memory control, event streams, explicit built-in activation. |
| Inspector (`apps/omnicode-inspect`) | **Stable** | Read-only view over `/api/v1/debug`: services, DI graph, events, transcript, search, model catalog, interactions. |
| Visualizer (`omnicode vis`) | **Stable** | Read-only daemon/web view over on-disk session artifacts. |
| Remote Control (`omnicode rc`) | **Preview** | Tunnel registration and HTTP/WebSocket forwarding through the OmniCode relay. |
| Mobile app | **Deferred** | Not present in the current `apps/` tree; see `docs/en/architecture/mobile-old-inventory.md`. |
| Electron desktop app | **Deferred** | Planned in `docs/plans/web-app-and-electron-plan.md`; not shipped. |

## Agent runtime

| Capability | Status | Notes |
|---|---|---|
| Durable sessions | **Stable** | `state.json` + append-only `wire.jsonl`; restore and replay. |
| Undo / fork / export / apply | **Stable** | CLI subcommands and web routes; fork can slice at a historical turn. |
| Streaming turns and retries | **Stable** | Provider retry, step retry, usage accounting, turn terminal states. |
| Compaction and microcompaction | **Stable** | Prepared compaction, structural identity, age-gap clock, context budgets. |
| Goals and continuation | **Stable** | Create/get/update/budget tools, pause/resume/cancel, no-progress detection, completion gate. |
| Plan mode | **Stable** | Enter/exit tools and review flow; plan exits remain approval-gated. |
| Subagents | **Stable** | Built-in `agent`, `coder`, `explore`, `plan` profiles; isolated contexts; parallel dispatch. |
| Teams / swarm | **Experimental** | Team tools, task board, and swarm coordination are usable but still evolving. |
| Tower orchestration | **Experimental** | Plan/spawn/merge/rebase/review/mission tools behind the feature flag. |
| Cron and scheduled work | **Stable** | Create/list/delete tools, durable jobs, turn origin metadata. |
| Worktrees | **Stable** | List/create/remove tools and workspace integration. |
| Workflows | **Experimental** | Declarative workflow tool and runtime. |
| Context inspection | **Stable** | `GetContextRemaining`, `NewContextWindow`, context-usage surfaces. |
| Session search | **Stable** | Global and session-local search with index/live routes and honest incomplete states. |
| Interactive questions | **Stable** | Ask-user tool with single/multi/other answers across CLI, web, Telegram. |
| Approval liveness | **Stable** | Approval floors, watchdog, session-scoped remembered decisions. |

## Tools

Built-in tools are admitted per agent profile. Read-only tools are safe by
default; mutating and execution tools follow the permission policy.

| Family | Tools |
|---|---|
| Files | `Read`, `Write`, `Edit`, `ApplyPatch`, `RestoreFile`, `ReadMediaFile`, `NotebookEdit` |
| Search | `Grep`, `Glob`, `SearchSessions`, `Lsp` |
| Shell | `Bash` |
| Web | `WebSearch`, `FetchURL` |
| Interaction | `AskUserQuestion`, `RequestPermissions`, `NotifyUser` |
| Planning and goals | `EnterPlanMode`, `ExitPlanMode`, `CreateGoal`, `GetGoal`, `UpdateGoal`, `SetGoalBudget` |
| Tasks and scheduling | `TaskList`, `TaskOutput`, `TaskStop`, `WaitFor`, `CronCreate`, `CronList`, `CronDelete`, `TaskBoardCreate`, `TaskBoardUpdate`, `TaskBoardList` |
| Collaboration | `Agent`, `AgentSwarm`, `TeamCreate`, `TeamJoin`, `TeamLeave`, `TeamList`, `Team`, `Workflow`, `Arena` |
| Git workspaces | `WorktreeList`, `WorktreeCreate`, `WorktreeRemove` |
| Records | `ArtifactRecord`, `SourceRecord` |
| Skills | `Skill` |
| Memory | `memory_search`, `memory_save`, `memory_forget`, `memory_manage` |
| Computer use | `ComputerScreenshot`, `ComputerClick`, `ComputerType`, `ComputerKey`, `ComputerApplication` |
| Tower | `TowerInit`, `TowerPlan`, `TowerSpawn`, `TowerMerge`, `TowerRebase`, `TowerReview`, `TowerMission`, `TowerSend`, `TowerInbox`, `TowerFinding`, `TowerStatus`, `TowerComplete`, `TowerTeardown` |
| MCP | `mcp__*` (server-qualified) |

Platform limits: computer control is implemented for supported desktop
backends; unsupported platforms return explicit capability errors. Shell
behavior differs on Windows and requires Git Bash.

## Providers and protocols

| Protocol | Status | Typical providers |
|---|---|---|
| OpenAI Chat Completions | **Stable** | OpenAI, DeepSeek, Groq, Qwen, MiniMax, Mistral, OpenRouter, compatible gateways |
| OpenAI Responses | **Stable** | OpenAI Responses API |
| Anthropic Messages | **Stable** | Claude |
| Google GenAI | **Stable** | Gemini |
| Vertex AI | **Stable** | Gemini on Vertex |
| Managed OmniCode account | **Stable** | OAuth device flow and platform API key |
| OpenAI-compatible custom registries | **Stable** | `api.json` registries with refresh and model sync |

Endpoint admission rejects credentials in URLs and plaintext HTTP to public
hosts unless `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP=1` is set.

## Security and trust

- Workspace trust gate before command execution; pre-trust code resolves
  commands through `resolveCommandPath`.
- Permission modes `manual`, `auto`, `yolo`; policy chain plus session memory.
- Sensitive-path and git-control guards; yolo bypasses approval asks but not
  hard policy.
- MCP private/link-local endpoint rejection unless explicitly allowed.
- OAuth metadata/registration/token/refresh/revoke and redirects pass endpoint
  admission.
- Secure-write capability on supported filesystems; typed unsupported results
  elsewhere.
- Memory provenance/trust/sensitivity; `secret` memory never reaches a provider.
- Secret redaction in logs, telemetry, errors, exports, and tool output.

## Persistence and observability

| Capability | Status | Notes |
|---|---|---|
| `minidb` store | **Stable** | In-memory KV + WAL/snapshot durability. |
| Transcript data layer | **Stable** | L1 store, idempotent L2 operations, granularity-gated subscriptions, view registry. |
| Session export/import | **Stable** | ZIP export, migration from Claude Code/Codex/Qwen Code installs. |
| Telemetry | **Stable** | Local-only transport; no paths, env values, tokens, or raw error text. |
| Debug channels | **Stable** | `/api/v1/debug` services, DI graph, events, transcript, search; off by default in production flags. |

## Verification

| Check | Command |
|---|---|
| Workspace/package graph | `pnpm check:workspace` |
| Kernel layering and cycles | `pnpm check:architecture` |
| App-package direction | `pnpm check:app-layering` |
| Dependency consistency | `pnpm check:deps && pnpm check:phantom-deps` |
| Generated artifacts | `pnpm check:generated` |
| Test reachability | `pnpm check:tests` |
| Typecheck coverage | `pnpm check:typecheck` |
| Docs and translations | `pnpm docs:check` |
| Skills | `pnpm check:skills` |
| Full local gate | `pnpm preflight` |
| Repository summary | `pnpm check:project` |

## Known gaps

- The web UI is a preview shell; the complete chat renderer and visible
  branding remain owned by `docs/plans/web-app-and-electron-plan.md`.
- Mobile is not in the current tree.
- Electron is planned, not shipped.
- Tower, teams/swarm, workflows, and computer control are experimental and may
  change without a major version.
- Chinese docs mirror the stable manual but may lag newly added English pages;
  `docs:check` enforces structural parity, not freshness of prose.
- Release automation is deliberately conservative: publishing requires the
  release workflow and separate owner approval.
