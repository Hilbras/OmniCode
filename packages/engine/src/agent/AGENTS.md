# agent — agent-scope runtime

## Role and non-goals

`packages/engine/src/agent` holds the per-agent runtime: the state-machine loop,
context memory and compaction, tool registry/executor/policy, permissions,
prompts, profiles, media, agent-side MCP tools, tasks, undo, and agent state.

Not here: session lifecycle and profiles (`session/`), app bootstrap/config
(`app/`), MCP transports (`mcpCore/`), the pure LLM kernel (`human/`), or tool
implementations (`packages/Tools`).

## Entry points and ownership

- `loop/loopService.ts` drives turns; `loop/machine/` adapts the `human/` agent
  and tool machines and is the only agent path allowed to import their
  implementation modules.
- `contextMemory/` owns conversation history, tool exchanges, hooks, and
  compaction handoff; `fullCompaction/` and `contextProjector/` are separate
  services around it.
- `toolRegistry/` owns tool registration and the built-in assembly service;
  `toolExecutor/`, `toolPolicy/`, `toolApproval/`, `toolActivation/`,
  `toolDedupe/`, `toolSelect/`, and `toolResultTruncation/` own execution.
- `permissionPolicy/`, `permissionGate/`, `permissionMode/`, and
  `permissionRules/` own approval modes and rule matching.
- `profile/`, `prompt/`, `command/`, `runtimeBinding/`, `scopeContext/`, and
  `state/` own agent identity, prompts, commands, runtime leases, and state.
- `mcp/` turns MCP servers into agent tools and emits MCP events; it does not
  own transports or session overlays.
- `media/`, `task/`, `undo/`, `blob/`, `usage/`, `tokenCounting/`, and
  `replayBuilder/` own their named agent concerns.
- `team/` owns the in-memory team lifecycle and shared task list, arena model
  comparison, workflow budget ledger, forked-context cache, and background-task
  notification queue. `team/teamTools.ts` registers the `Team` tool and
  `team/arenaTool.ts` registers the `Arena` tool; both are admitted through
  profiles and permission rules.

## Registration, events, and session rules

- Tools are contributed with `registerAgentToolService` in
  `toolRegistry/toolContribution.ts`, or through `Feature.contributeTool`.
  `BuiltinToolAssemblyService` copies contributions into the agent scope.
- A tool is visible to the model only if the active profile lists its name in
  `packages/engine/src/session/agentLifecycle/profile/profiles.ts`. Approval is
  separate: safe additions go in `permissionPolicy/policies/default-tool-approve.ts`.
- Agent state is event-sourced. Durable `AgentEvent2` classes declare `type`,
  `durable`, and a zod schema; new state uses `defineState` and must be
  contributed by `AgentStateService`. Replay comes from `wire.jsonl`.
- The loop is turn-driven; do not add a second loop or a parallel step scheduler.
  Tool execution goes through the executor so permissions, truncation, dedupe,
  and event recording stay in one path.
- Session-owned data (session id, cwd, workspace context, MCP handle, profiles)
  is injected into the agent scope; do not reach into `session/` internals.

## Import boundaries

- This package is inside the engine, so the engine rules apply: import leaf
  packages only (`base`, `auth`, `minidb`, `tree-sitter-bash`).
- Never import `packages/Tools`, `packages/Addons`, `packages/memory`, `core`,
  `SDK`, `API`, `server`, or `ACP` from `src/`.
- `human/` is the pure kernel. Only `agent/loop/machine` may import its
  implementation; other agent code uses the vocabulary contracts exported through
  `#human/...` and the compatibility types under `#/llm-adapter/...`.
- Run `pnpm --filter @hilbras/omnicode-engine lint:imports` after moving imports.

## Generated manifests

- New or changed durable events: `pnpm --filter @hilbras/omnicode-engine
  gen:wire-manifest`.
- New agent state contribution or snapshot shape: `gen:state-manifest`.
- New config section under `agent/`: `gen:config-manifest`.
- Contract-surface changes: `gen:contract-types`.

Never hand-edit `packages/engine/docs/wire-manifest.d.ts`,
`packages/engine/docs/state-manifest.d.ts`, or
`packages/engine/docs/config-manifest.toml`.

## Tests

Tests mirror source under `packages/engine/test/agent/` — `loop/`,
`toolExecutor/`, `toolRegistry/`, `permissionPolicy/`, `permissionMode/`,
`contextMemory/`, `fullCompaction/`, `contextProjector/`, `mcp/`, `media/`,
`task/`, `team/`, `undo/`, and the other sibling directories. Stubs and shared
harness live in `test/agent/*/stubs.ts`, `test/harness/`, and `test/stubs.ts`.

```bash
pnpm --filter @hilbras/omnicode-engine typecheck
pnpm --filter @hilbras/omnicode-engine exec vitest run test/agent
pnpm --filter @hilbras/omnicode-engine test
```

## Local traps and where new logic belongs

- Registering a tool without the profile allowlist creates a silent no-op.
- Adding a state key without contributing it to `AgentStateService` leaves it
  unreadable; adding a durable event without a schema fails registration.
- The loop and tool machines are stateful; do not bypass them for a quick
  synchronous path. LLM calls go through `llmRequester/`, not a provider SDK.
- Add permission logic to the policy chain, not to individual tools.
- Add tool implementations in `packages/Tools`; add agent-only services here.

## Do not add here

Do not add session-scope services, app bootstrap/config, MCP transports, tool
implementations, UI code, a second agent loop, or direct provider SDK calls.


## Auto-mode context

`permissionPolicy/autoModeContext.ts` extracts the latest genuine user request and recent tool names for auto mode. Workspace writes require explicit edit intent; injected/non-user messages do not count. Sensitive-file and git-control policies run before the auto classifier.


## Microcompaction

`contextMemory/microcompaction.ts` evicts old tool results and media before a request reaches the provider. `llmRequesterService.resolveRequest` applies it to turn requests (callers with explicit `messages` and isolated operations keep their own); the loop's retry-reset applies the same projection to the machine mirror. It preserves system messages, recent user messages, recent turns, and assistant/tool pairing. Evicted Read/ReadMediaFile results are reported as `evictedReads`, and the requester calls `IAgentFileReadCacheService.disarm(path)` for them: the placeholder carries a re-read hint, and a later write is refused until the model reads the file again (`FILE_READ_EVICTED`). A fresh `record()` re-arms. The age-gap trigger from the qwen reference is **not** implemented: the replay transcript has per-message times but the live context service does not, so it needs a state-shape change rather than a local option.


## Tool output budgets

`toolResultTruncation/toolResultTruncationService.ts` resolves per-tool output budgets via `resolveToolResultMaxChars`. Full output is spilled to disk with head/tail preview; flagged-truncated results spill even when below the current per-tool cap.


## Notification admission

`team/taskNotificationQueue.ts` caps pending notifications, coalesces by task id, evicts the oldest interim update before terminal results, and rejects a new update when every pending result is terminal. `TaskService` owns durable scheduled/delivered keys; the queue is the admission policy seam and is not yet composed into that direct scheduler.


## Team persistence

`team/teamPersistence.ts` provides atomic JSON persistence for teams, members, and shared tasks. `TeamService` supports `load`, `flush`, `exportState`, and `restoreState`; mutations queue saves. Production Arena runners and the worktree fleet remain explicit deferrals.


## Trajectory evals

`agent/evals/trajectory.ts` scores required/forbidden tools, turn/cost/token budgets, and final-text assertions. Use it for trajectory tests instead of brittle full-prose snapshots. `agent/evals/suite.ts` runs a whole suite: a throwing case fails (never skips), an empty suite fails, optional cases report without gating, and `evalGateExitCode` is the CI decision. No CI job calls it yet.


## Command canonicalization

`permissionPolicy/commandCanonicalization.ts` canonicalizes plain commands and shell wrappers, strips only safe env prefixes, and hashes complex scripts as opaque. Bash denial/approval fingerprints use the canonical form.


## Reviewer lane

`interaction/reviewer/reviewerLane.ts` (`admitReviewer`) decides whether an approval `ask` may be resolved by an automated reviewer. It only ever receives `ask` — `approve`/`deny` are final and never reviewed — and never a `requires_human: true` ask. Only a `fallback-ask` origin reaches the lane; boundary origins (`sensitive-file-access-ask`, `git-control-path-access-ask`, `dangerous-command-ask`, `auto-mode-classifier`, `exec-policy`, `user-configured-ask`) defer without consulting it or spending budget. No lane, exception, reject, unclear answer, or timeout all `defer` to the user; a timeout aborts the lane and races its promise so a lane ignoring its signal cannot hang the gate. The deadline is the lane's own `timeoutMs`, which `reviewerLaneService` fills from the `reviewer` config. `AgentToolApprovalService.setReviewerLane()` installs one; it is consulted before `PermissionApprovalRequested` is dispatched, approves through the normal resolution path when the reviewer agrees, and otherwise prompts the user unchanged. `ReviewerGuard` caps reviews per session and opens a circuit after consecutive non-decisive answers; an approval applies only when the reviewed ask still matches the call's identity.

`interaction/reviewer/reviewerScope.ts` is the scope classifier. It reviews local file reads, local file writes, and diffs, and refuses shell, network, delegation, interactive, unknown, and protected-path surfaces (`isSensitiveFile`). A `search` display is refused because the only producer is the outbound WebSearch tool. `interaction/reviewer/reviewerPrompt.ts` builds the entire reviewer input from the ask payload (never the conversation) and parses only the exact `{"decision":...}` shape. `interaction/reviewer/reviewerSampling.ts` resamples up to `MAX_REVIEWER_SAMPLES`, requires unanimity to approve, stops at the first reject, and truncates an exhausted sample budget into `unclear` with a checkpoint. `interaction/reviewer/llmReviewerLane.ts` is the lane over a `ReviewerModel` seam; `interaction/reviewer/reviewerLaneService.ts` (`AgentReviewerLaneService`) composes it from the `reviewer` config, marks the request `isolated` (no world state, no main-conversation history), and installs it; the feature is `features/reviewer/reviewerFeature.ts`. Disabled by default.

`interaction/reviewer/reviewerElicitation.ts` (`resolveElicitation`) is the MCP elicitation path: `admitElicitation` still runs first, and an elicitation whose JSON schema can require values is human-required and never reaches the lane; only a provably field-free schema may be auto-acknowledged by a reviewer approval. No client transport calls it yet.

## Exec-policy rules

`permissionPolicy/execPolicy/execPolicy.ts` is the data-only shell approval DSL: `loadExecPolicy` validates a `version: 1` file (rules + `opaque` decision) and rejects any `examples` entry its own rule does not match or that another rule shadows. `execPolicyWriter.ts` pins a self-test pair on every rule it persists from a user approval — the approved command as a `matches: true` example and the persisted prefix with its last word mutated as `matches: false` — so a later hand-broadening of the prefix (say `git status` widened to `git`) fails at load instead of silently allowing more than the user approved. `ruleSuggestion.ts` derives the narrowest allow-rule for an approved command (root + known subcommand, arguments wildcarded — `git log -5` → prefix `["git","log"]`; value-taking global options are skipped with their values, so `git -C /repo log` → `["git","log"]`): the Bash tool attaches it to its command display as `suggestedRule`, the approval panel previews it on the "always" choice ("Saves rule: git log *"), and the persistence service hands it to the writer, which trusts it only as a strict prefix of the canonical command tokens. Restricted roots — shells (`bash`, `sh`, `zsh`, `cmd`, `powershell`, `pwsh`, …), destructive filesystem/permission commands (`rm`, `chmod`, `chown`, `dd`, `mount`, …), signal/process and system-power commands (`kill`, `shutdown`, …), and wrappers that run another command (`sudo`, `doas`, `env`, `xargs`, …) — get no suggestion at all, and the writer re-checks the suggested root and persists the exact canonical tokens instead, so an "always" approval can never save a wildcard under them. Anything the canonicalizer refuses (metacharacters, opaque) gets no suggestion and falls back to the exact-command rule. `matchExecPolicy` canonicalizes NFD+case, treats shell metacharacters and unresolved quoting as opaque (decision from the file, `forbidden` by default), prefers alternative argv over prefix and longer over shorter, keeps a sticky rule on a tie, and returns `prompt-user` when nothing matches. `policies/exec-policy-rule.ts` applies it in the chain through two passes: `ExecPolicyVerdictPermissionPolicyService` returns only `forbidden`/`allow` and keeps the early position (after the sensitive-file and git-control policies, before the auto-mode classifier, so a rule can only narrow and a `forbidden` is final), while `ExecPolicyPromptPermissionPolicyService` returns only `prompt`/`prompt-user` and sits after `session-approval-history`, so a command the user already approved for the session is not asked about again on every repeat. `AgentPermissionPolicyService.setExecPolicy()` installs the policy on both passes.

`execPolicy/configSection.ts` registers the `execPolicy` section (`{ path }`, strict) naming the policy file, and `execPolicy/execPolicyLoader.ts` loads it: `readExecPolicyFile` maps unreadable files and invalid JSON into `ExecPolicyLoadError` carrying the path, `resolveExecPolicyPath` expands `~` and resolves relative paths against the Omnicode home — never the workspace, because the file carries approval rules — and `loadExecPolicyFromConfig` re-raises every load failure as `config.invalid`. `AgentPermissionPolicyService` composes the policy at agent-scope creation; a broken file fails agent creation instead of silently running with no exec policy. A rule with `hosts` amends its `allow`: the amendment rides on the approval's `executionMetadata` (`execPolicyAllowedHosts`, read back with `execPolicyAllowedHostsFromMetadata`) and the executing tool must refuse to run when it cannot confine the command's network to those hosts.

## Read-only shell predicate

`tool/read-only-shell.ts` is the one answer for "can this shell call overlap": `isReadOnlyShellCall({name,args}, parser)` / `classifyReadOnlyShell` accept only `Bash`, delegate parsing to `tool/read-only-command.ts`, fail closed without a parser or with malformed args, and memoize trimmed command text in a bounded process cache. The auto-mode classifier uses it — do not call `isReadOnlyBashCommand` directly from permission or scheduling code.

## Tool scheduling

`toolExecutor/toolScheduler.ts` runs the tool calls of one batch, blocking only on conflicting accesses — non-conflicting calls start together. `OMNICODE_TOOL_CONCURRENCY` (positive integer, resolved when the batch scheduler is created) caps how many run at once and queued calls start as slots free; unset or invalid means unlimited. Conflict blocking is unchanged by the cap.

## Typed world-state diffs

`contextProjector/worldState.ts` renders world state as structured sections instead of free prose: flat typed values only, RFC 7396 merge-patch deltas (`null` deletes), a baseline tracked by `WorldStateTracker` (full first, then deltas, periodic full re-render), `resetBaseline()` after compaction, and a labelled full-render fallback for undiffable input. `worldStateAssembler.ts` builds the state from goal + todos (`goal.*`, `todos.*`, quiet turns emit nothing), and `worldStateProvider.ts` (`IAgentWorldStateProvider`) supplies it live from `IAgentGoalService`/`IAgentTodoService`. `llmRequesterService` appends the section as a trailing system message when the provider returns one, and the provider resets on `CompactionCompleted`; it binds into the requester through a lazy invoke (never a constructor dependency).

## Loop detection

`loop/textLoopDetector.ts` is the streaming text-loop detector: feed it assistant text or thinking deltas and it reports repeated phrases, alternating blocks, or a periodic tail, with fenced code excluded so generated code cannot trip it. It is pure — the caller owns the reaction. `loop/resultStagnationDetector.ts` is the tool-result detector: identify each call by name+args and each result by its output, mark reads with the shared `isReadOnlyToolName` predicate, and it reports `repeated-result`, `stateful-polling`, or `read-churn` (churn needs a non-read tool to arm first). `loop/textLoopWatchService.ts` is the caller in the agent scope for both: it watches the delta events plus `ToolCallStarted`/`ToolResultEvent` (correlated by `toolCallId`, synthetic results skipped, late results from an ended turn ignored), keeps one pending signal per channel per turn, and turns each into a `text_loop` or `result_stagnation` context-injection reminder at the next step boundary. A shared per-turn cap `OMNICODE_LOOP_REMINDER_CAP` (default 3) bounds both channels, and `OMNICODE_TEXT_LOOP_BREAKER=0` / `OMNICODE_RESULT_STAGNATION_BREAKER=0` disable one channel each. It never mutates history mid-stream and never stops a turn. Register a new channel by adding a variant constant in `loop/textLoopWatch.ts` and a pending slot in the watch service — do not mutate history or throw from the handlers.

## Mid-turn input queue

`loop/inputQueue.ts` + `loop/inputQueueService.ts` type mid-turn input as `steer | mail | tool_output`. Precedence at a step boundary is fixed (`steer → tool_output → mail`), FIFO inside a channel, each capped at 16 with the oldest dropped. Tool output is last-writer data: it is discarded unless its `toolCallId` is still in the running set, and passive mail only wakes a loop when its producer sets `wake`. The service is registered in the agent scope but `loopService.ts` does not drain it yet — do not add a second path for the same input.

## Truncation continuation

`loop/outputEscalation.ts` owns what happens when a turn's last step ends `truncated` with no tool calls: the loop continues the turn once so the model can finish its cut-off text — the partial output is already in context history, so the continuation request sees it and nothing is re-derived. The decision is pure (`shouldContinueTruncatedTurn`: `done` run only, once per turn, never over a stop request, never over a kill switch), and `evaluateSettle` arms it by notifying the machine with an empty prompt and dispatching a `warning` (`output-escalation`) with the budget outcome. `OMNICODE_OUTPUT_ESCALATION=0` disables it and preserves the old contract (turn ends immediately, `truncated: true`). A cap raise is separate and optional: `IAgentLLMRequesterService.escalateTurnOutput(turnId)` raises the turn's cached output budget to the model's declared limit only when the turn resolves less and no explicit `modelOverrides.maxCompletionTokens` user cap exists — in the default configuration the budget already equals the model limit, so the continuation itself is the value, not the raise.

## Cost gate

`usage/costGate.ts` is the pre-call budget check: `projectedCallCost` is a lower bound (prompt tokens at the input rate plus one output token), `checkPreCallCost` refuses when spend plus projection exceeds the limit, and `assertPreCallCost` throws `usage.budget_exceeded`. Unknown pricing never refuses; it returns `reason: 'unknown-pricing'`. `usage/costGateService.ts` (`AgentCostGateService`) supplies the prices from `costLimits` config (`limitUsd`, `modelPrices`) via `usage/modelPriceTable.ts`, and treats a missing or ≤ 0 limit as "no budget". `llmRequesterService` calls it before every request; never price a model by hard-coding a table here.

`usage/costLedger.ts` + `usage/costLedgerService.ts` (`AgentCostLedgerService`, agent scope) record what the gate priced: it prices every recorded usage through the same gate table and reports `{ spentUsd, unknownPricing, liveRecords, currentTurn, turns, goals }`. Session spend is priced from the persisted per-model usage state, so it survives replay where session usage persists; turn/goal breakdowns are live-session state and `liveRecords: 0` with non-zero `spentUsd` means they were reset by a replay, not that the session had no per-turn spend. `features/goal/goalService.ts` claims each goal-driven turn via `attributeGoalTurn` so goal spend follows the goal.

## Quota circuit and ordered fallback

`usage/quotaCircuit.ts` is a pure per-provider circuit: `quotaCircuitFailureKind` counts only quota-exhausted and auth rejections (rate limits and 5xx stay transient), the circuit opens after repeated counted failures, reports `{ state, consecutiveFailures, lastFailureKind, openedAt, reopensAt }`, auto-closes after the cooldown but keeps the count so one more failure re-opens it, and `recordSuccess` clears the scope. It never refuses the primary model by itself — the operator chose it — and `llmRequesterService` reports `providerQuotaStates()` from the same instance.

`usage/fallbackChain.ts` is the pure ordered selector: candidates already in the chain (including the primary) are rejected, a candidate must cover every required capability (no tool/context downgrade), ownership means the record names its provider or endpoint *or* the catalog resolves the model to a configured provider (so `defaultProvider` bindings are owned), circuit-open providers are rejected, and ranking is capability score, then ownership, then configuration order. `llmRequesterService` composes it: fallback is opt-in via `OMNICODE_MODEL_FALLBACK`, never applies when the caller pinned `modelAlias`, tries each configured model once, resolves and re-prices the candidate before claiming anything (`onAttemptRetry`, then `resolveRequest`/`assertCostBudget`, then the warning), and reports every switch through a `model-fallback` warning plus a log line. When nothing is eligible the original error is rethrown and a warning log lists every rejection reason.

## Abort terminal latch

`toolExecutor/abortContract.ts` (`AbortContract`) latches one terminal outcome per abortable unit: the first of complete/abort/fail wins, a late finish or late abort is discarded, `aborted.handled` says whether a running handler was cut short or none started, `release()` is true once for lock accounting, and `accounting()` reports `handlerMs` (0 when never started) and `drainMs` separately. It is pure; the executor still owns signal plumbing and event emission.

## Post-compaction file restoration

`fullCompaction/fileRestoration.ts` renders the files the agent touched back into context after compaction (`## Files Touched Before Compaction`). It never discovers paths itself — it reads only what the caller hands it — retries each path at most twice, drops paths that keep failing, and re-fences bodies with a fence longer than any backtick run inside them so a file cannot escape its block. Per-file, file-count, and whole-section caps are enforced with visible omission notes. `touchedFilesTracker.ts` feeds it from successful read/write tool results (one entry per path, writes survive later reads, 64-path bound), and `fullCompactionService` restores those files into the summary before the wire-recovery pointer; read failures are swallowed.

## Symlink-safe path guards

`tool/path-access.ts` resolves physical targets with `physicalPathForGuard` (nearest existing ancestor for new paths), re-checks sensitive/workspace rules on the physical path, rejects escaping symlinks, and supports intentionally symlinked workspace roots via `physicalWorkspaceConfig`.

## Goal continuation after agent close

`features/goal/goalService.ts` pauses an active goal with reason `Paused after agent closed` when its agent scope closes — a lifecycle artifact, not a decision to stop. On the first real user turn after the session is reopened, `handleTurnLaunched` auto-resumes exactly that reason (`applyLifecycle(..., 'active', ..., 'runtime')`), so the normal turn-end continuation drives the task forward; an intentionally paused goal (any other reason) and goal-continuation turns are untouched. Without this, a task stalls after every restart until the user says "continue".
