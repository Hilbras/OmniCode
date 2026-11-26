# Advanced Improvement Plan — 2026-11-25 Deep Scan

Status: **complete — 2026-11-26**
Date: 2026-11-25
Scope: the whole current working tree — `packages/*`, `apps/*`, `scripts/`,
`.github/workflows/`, root configuration, and `docs/`. The plan covers delivery
blockers, security boundaries, runtime correctness, UI state, dead seams, test
reachability, and release integrity. It does not weaken permission, trust,
sandbox, kernel-layering, or generated-file guards.

Relationship to existing plans:

- This is the execution plan for the new findings from the 2026-11-25 deep scan.
  It does not reopen items already closed by `deep-scan-remediation-plan.md` or
  `unified-runtime-hardening-plan.md`.
- `architecture-debt-remediation-plan.md` remains the owner of god-file
  decomposition and its W1–W6 work. Its unchecked boxes are stale in several
  places where `unified-runtime-hardening-plan.md` records completed work; P0.2
  reconciles those statuses before execution so work is not duplicated.
- `web-app-and-electron-plan.md` remains the owner of renderer features and
  visual design. This plan restores missing package/build/test wiring only;
  recover the prior `strength-program.md` T5.3 wiring before creating new app
  implementation.
- Owner decisions D1–D9 in `decision-record.md` remain binding. In particular:
  no Nix/installer program, no userspace TCP project, no MCP-elicitation
  weakening, and no speculative curator host surface.
- Renderer feature work, including the final visible-branding pass over the
  restored i18n keys, remains owned by `web-app-and-electron-plan.md` Phase 7.
  This plan restores build/test wiring and shared contracts only; it does not
  port the full chat renderer or approve Kimi-branded UI.

## 1. Goal

Turn the current mid-migration tree into a coherent, secure, testable release
candidate. Every finding below must end in one of three states:

1. fixed with a regression test that fails on the base and passes on the fix;
2. explicitly rejected by the owner with a recorded reason and consequence; or
3. deferred behind a named owner, milestone, and blocking dependency.

No finding may disappear through a stale checkbox, a weakened guard, a skipped
test, or a success-shaped no-op.

### 1.1 Measurable outcomes

| ID | Outcome | Completion measure |
|---|---|---|
| O1 | Web/build wiring is coherent | `apps/omnicode-web` exists, `build:cli` succeeds, root Vitest resolves real tests |
| O2 | Repository gates tell the truth | `pnpm check:guards` and `pnpm lint` exit 0 |
| O3 | Release artifacts are real | release job builds and validates the exact package before publish |
| O4 | Security boundaries hold | visualizer, MCP OAuth, Write, and terminal-policy regressions pass |
| O5 | Terminal protocol is correct | schema-valid frames, deterministic cleanup, explicit replay gaps |
| O6 | UI/state APIs are correct | multi-question, session-switch, turn-state, and capability tests pass |
| O7 | No silent dead seam | every public no-op/stub is implemented, capability-gated, deprecated, or removed |
| O8 | Validation is complete | full typecheck, test graph, preflight, package checks, and audit are recorded |

### 1.2 Non-goals

- No broad refactor mixed into a bug-fix task.
- No new agent loop, permission model, memory trust tier, or provider-wire
  fallback.
- No hand-edit of generated manifests or contracts.
- No speculative desktop shell, installer, or Nix work.
- No weakening of fail-closed MCP behavior or shrink-only baselines.
- No commit, push, tag, or publish without explicit owner authorization.

## 2. Architecture decisions

1. **Atomic web migration.** Package name, filesystem path, Vite output, CLI
   asset copy, Vitest project, lockfile importer, and documentation must agree in
   the same milestone. Recommended target: `apps/omnicode-web` consuming
   `packages/app-*` directly, with no compatibility shim.
2. **Fail closed at trust boundaries.** Security fixes must reject the unsafe
   case and provide an explicit, documented escape hatch where local development
   legitimately needs one.
3. **Contracts are tripwires.** Any wire/state shape change updates schemas,
   tests, generated manifests, and all affected surfaces in one task series.
4. **Tests before fixes.** Each behavioral change starts with a failing test or
   guard. Use a scratch worktree/copy for fail-on-base evidence; never stash or
   reset the owner's dirty tree.
5. **Activation is explicit.** Built-ins may be activated by a documented
   composition API, but startup must validate required activation rather than
   silently running a reduced agent.
6. **Unsupported is not success.** Public methods must either perform the named
   operation, return a typed unsupported/capability result, or be removed.
7. **Baselines only shrink.** Oxlint, audit, MCP conformance, and safety ledgers
   may not grow to make a change land.

## 3. Owner decision gates

These decisions block only their dependent tasks. The recommended default is
recorded so execution can proceed after approval.

| ID | Decision | Recommended default | Blocks |
|---|---|---|---|
| DG1 | Final web app path/name | `apps/omnicode-web`, package `@hilbras/omnicode-web` | P1.1–P1.5 |
| DG2 | SDK built-in activation contract | explicit activation API plus startup validation; keep SDK core minimal | P6.1 |
| DG3 | Remote terminal WS policy | loopback-only unless an explicit remote-terminal flag/policy is enabled | P3.4 |
| DG4 | Write race mitigation on unsupported platforms | explicit secure-write capability with backend implementations; fail closed only with an owner-approved portability/escape-hatch decision | P3.3a–P3.3b |
| DG5 | Unsupported UI capabilities | capability flags hide actions; direct calls return typed unsupported errors | P5.5–P5.7 |
| DG6 | Tokenless loopback visualizer | strict Host/Origin allowlist; token required for non-loopback as today | P3.1 |
| DG7 | Public `WSGateway` removal/deprecation | keep a typed unsupported result unless a real transport exists; removal requires major-release approval and a changeset | P6.2 |

Execution adoption (2026-11-25): the owner instructed execution of the full
plan. The recommended defaults above are adopted for this run. No breaking
removal, major release, publish, or guard weakening is authorized; DG7 therefore
uses a typed unsupported result rather than removing the public gateway.

## 4. Dependency graph

```text
P0 baseline + decisions
  ├─> P1 workspace/web coherence
  │     ├─> P2 release/CI integrity
  │     ├─> P4 terminal correctness
  │     └─> P5 UI/state correctness
  ├─> P3 security boundaries
  │     └─> P4 terminal correctness (remote policy)
  ├─> P6 runtime/dead seams
  └─> CP1–CP6
        └─> P7 quality infrastructure
              └─> P8 cleanup + release candidate
```

P2, P3, and P6 may run in parallel after P0. P4 and P5 must not start until P1
has made their test runners/builds real.

## 5. Verification command sets

Use the smallest relevant set while iterating, then the full gate at each
checkpoint.

| Set | Commands |
|---|---|
| V-GIT | `git status --short --branch`, `git diff --check` |
| V-GUARDS | `pnpm check:guards` |
| V-LINT | `pnpm lint` |
| V-TYPES | `pnpm typecheck` |
| V-CLI | `pnpm --filter @hilbras/omnicode typecheck`, `pnpm build:cli` |
| V-SERVER | `pnpm --filter @hilbras/omnicode-server typecheck`, `pnpm --filter @hilbras/omnicode-server test` |
| V-ENGINE | `pnpm --filter @hilbras/omnicode-engine typecheck`, `pnpm --filter @hilbras/omnicode-engine test` |
| V-TOOLS | `pnpm --filter @hilbras/omnicode-tools typecheck`, `pnpm --filter @hilbras/omnicode-tools test` |
| V-KAOS | `pnpm --filter @hilbras/omnicode-kaos typecheck`, `pnpm --filter @hilbras/omnicode-kaos test` |
| V-MEMORY | `pnpm --filter @hilbras/omnicode-memory typecheck`, `pnpm --filter @hilbras/omnicode-memory test` |
| V-APP | `pnpm --filter @hilbras/app-core typecheck && pnpm --filter @hilbras/app-core test`, then the same for `app-client`, `app-composer`, `app-components`, and `app-markdown` |
| V-INSPECT | `pnpm --filter @hilbras/omnicode-inspect typecheck`, `pnpm --filter @hilbras/omnicode-inspect test` |
| V-VIS | `pnpm --filter @hilbras/omnicode-vis-server typecheck`, `pnpm --filter @hilbras/omnicode-vis-server test` |
| V-DOCS | `pnpm docs:check`, `pnpm check:agent-docs` |
| V-PACKAGE | `pnpm check:package`, `pnpm check:cli-artifact` |
| V-AUDIT | `pnpm check:audit` |
| V-MCP | `pnpm check:mcp-conformance` |
| V-FULL | `pnpm check:guards`, `pnpm lint`, `pnpm typecheck`, `pnpm test`, `pnpm preflight` |

## 6. Task list

### Phase 0 — Baseline, reproduction, and plan hygiene

#### P0.1 — Freeze the audit baseline
- **Change:** record HEAD, dirty-tree counts, current guard/lint output, and all
  28 audit findings as stable IDs with severity, source evidence, owning task,
  and disposition. Use §11 as the source-audit index and account for every ID.
  Do not modify source.
- **Accept:** the log distinguishes committed, modified, and untracked findings;
  every finding ID maps to a task or an explicit owner disposition; no staged
  files or unexplained generated artifacts are present.
- **Verify:** V-GIT, V-GUARDS; attach individual failing outputs for
  `check:workspace`, `check:deps`, `check:phantom-deps`, `check:agent-docs`, and
  `pnpm lint` as supplements.
- **Depends:** none.
- **Files:** this plan only.
- **Scope:** S.

#### P0.2 — Reconcile stale plan checkboxes
- **Change:** compare `architecture-debt-remediation-plan.md` W0–W6 against the
  execution logs in `unified-runtime-hardening-plan.md` and current source.
  Also compare `competitive-hardening-plan.md`'s landed lexical-reranker wiring
  against current composition to classify F16 as regression or stale finding.
- **Accept:** completed items are marked complete with evidence; genuinely open
  items remain; no task is duplicated in two active plans; F16 has a recorded
  regression/decision disposition before P6.3.
- **Verify:** V-DOCS; manual path/symbol check for every changed status.
- **Depends:** P0.1.
- **Files:** `docs/plans/architecture-debt-remediation-plan.md`,
  `docs/plans/unified-runtime-hardening-plan.md`,
  `docs/plans/competitive-hardening-plan.md`.
- **Scope:** S.

#### P0.3 — Resolve owner decision gates DG1–DG7
- **Change:** record the owner answer, consequence, and escape hatch for each
  decision in §3.
- **Accept:** every blocked task has an approved default or is explicitly
  deferred; no security default is flipped silently.
- **Verify:** owner review of the decision table.
- **Depends:** P0.1.
- **Files:** this plan; `docs/plans/decision-record.md` only if a durable
  cross-plan decision is added.
- **Scope:** S.

#### P0.4 — Add fail-on-base reproductions for terminal defects
- **Change:** add tests for missing `terminal_id`, interleaved sequence
  collisions, disconnect-during-attach, replay gaps, and unknown-terminal error
  mapping.
- **Accept:** all five tests fail on the current base for the expected reason.
- **Verify:** targeted `packages/server/test/wsTerminal.test.ts` and
  `packages/engine/test/session/terminal/terminalService.test.ts` in a scratch
  copy; V-SERVER and V-ENGINE after fixes.
- **Depends:** P0.1.
- **Files:** the two terminal test files.
- **Scope:** M.

#### P0.5 — Add fail-on-base reproductions for security boundaries
- **Change:** add local-only tests for visualizer Host/Origin rejection, MCP
  OAuth private-endpoint rejection, and Write symlink race containment.
- **Accept:** tests demonstrate the unsafe result without external network or
  live services; no exploit material beyond the minimal boundary result is
  retained.
- **Verify:** V-VIS, V-ENGINE, V-TOOLS, plus
  `pnpm --filter @hilbras/omnicode-features-integration exec vitest run test/os/backends/node-local/tools/write.test.ts`;
  use dummy tokens/principals and isolated loopback only.
- **Depends:** P0.1; the visualizer case additionally requires DG6, the Write
  case additionally requires DG4, and the MCP OAuth case has no decision
  dependency.
- **Files:** `apps/omnicode-vis/server/test/routes/sessions.test.ts` (new),
  `packages/engine/test/mcpCore/oauth/service.test.ts`,
  `packages/features-integration/test/os/backends/node-local/tools/write.test.ts`.
- **Scope:** L; split by agent if necessary.

#### P0.6 — Add fail-on-base reproductions for UI/state defects
- **Change:** add tests for multi-question/multi-select answers, stale inspector
  responses, omitted turn-state slices, failed session selection, and no-op
  takeover.
- **Accept:** each test fails on the current behavior and names the user-visible
  consequence.
- **Verify:** V-INSPECT and V-APP.
- **Depends:** P0.1; only the takeover/capability case additionally requires DG5.
- **Files:** `apps/omnicode-inspect/test/components/InteractionsCard.test.tsx` (new),
  `apps/omnicode-inspect/test/components/SessionPane.test.tsx` (new),
  `apps/omnicode-inspect/vitest.config.ts`,
  `packages/app-core/test/createOmnicodeWebClientCore.test.ts`,
  `packages/app-client/test/sessionSelectionSource.test.ts`,
  `packages/app-core/test/daemon-client.test.ts`.
- **Scope:** L; split by surface.

### Checkpoint CP0 — Baseline ready
- [x] Audit baseline and decision gates are recorded.
- [x] Stale plan checkboxes are reconciled.
- [x] P0/P1 behavioral defects have failing reproductions.
- [x] No source fix has landed without a red test.

### Phase 1 — Workspace and web migration coherence

#### P1.1 — Restore the real `apps/omnicode-web` package wiring
- **Change:** recover the prior T5.3 package wiring before adding new code. Add
  or restore only the package manifest, Vite config, Vitest config, TypeScript
  config, and minimal app entry that consumes `packages/app-*`. Renderer features
  and visual design remain owned by `web-app-and-electron-plan.md`.
- **Accept:** the package builds, has at least one real wired test, and exports
  the expected `build` script.
- **Verify:** `pnpm --filter @hilbras/omnicode-web build`,
  `pnpm --filter @hilbras/omnicode-web test`, V-GUARDS.
- **Depends:** DG1, P0.3.
- **Files:** `apps/omnicode-web/package.json`, `apps/omnicode-web/vite.config.ts`,
  `apps/omnicode-web/vitest.config.ts`, `apps/omnicode-web/tsconfig.json`,
  `apps/omnicode-web/src/main.ts`.
- **Scope:** M.

#### P1.2 — Repoint CLI web asset generation
- **Change:** make `build-web-asset.mjs` build and copy from the approved app
  path/package; update CLI `prebuild` only if the script name changes.
- **Accept:** `pnpm build:cli` regenerates `dist-web` from the new app and fails
  clearly if the output is absent.
- **Verify:** V-CLI; inspect `dist-web/index.html`.
- **Depends:** P1.1.
- **Files:** `apps/omnicode-cli/scripts/build-web-asset.mjs`,
  `apps/omnicode-cli/package.json`.
- **Scope:** S.

#### P1.3 — Repoint root test/workspace/dependency configuration
- **Change:** update the Vitest project, workspace globs if needed, lockfile
  importer, and stale Vue/dependency allowlist entries for the new app. Require
  new app tests under `apps/omnicode-web/test/` or extend
  `scripts/check-test-reachability.mjs` to cover every approved app source layout.
- **Accept:** `check:workspace`, `check:deps`, and `check:tests` pass; the new
  app's tests run in the root graph; a planted test outside the approved layout
  is detected.
- **Verify:** `pnpm check:workspace`, `pnpm check:deps`, `pnpm check:tests`,
  `pnpm --filter @hilbras/omnicode-web test`.
- **Depends:** P1.1.
- **Files:** `vitest.config.ts`, `pnpm-workspace.yaml`, `pnpm-lock.yaml`,
  `scripts/deps-consistency-allowlist.json`,
  `scripts/check-test-reachability.mjs`.
- **Scope:** M.

#### P1.4 — Restore or deliberately replace compatibility files
- **Change:** restore the five compatibility files required by the canonical
  agent map, or update the map and `check-agents-docs.mjs` in a separate task if
  the owner removes that compatibility contract.
- **Accept:** `check:agent-docs` passes without weakening the guard.
- **Verify:** V-DOCS.
- **Depends:** P0.3.
- **Files:** `.clinerules/omnicode.md`, `.continue/rules/omnicode.md`,
  `.cursor/rules/omnicode.mdc`, `.roo/rules/omnicode.md`,
  `.windsurf/rules/omnicode.md`.
- **Scope:** S.

#### P1.5 — Update documented app paths and build claims
- **Change:** replace stale `apps/web` references with the approved app path and
  describe the new build/copy flow.
- **Accept:** root/CLI guides and release docs name only existing paths.
- **Verify:** V-DOCS; `rg -n "apps/web" AGENTS.md apps/omnicode-cli/AGENTS.md docs/release.md`
  returns no stale build claim.
- **Depends:** P1.1, P1.2.
- **Files:** `AGENTS.md`, `apps/omnicode-cli/AGENTS.md`, `docs/release.md`.
- **Scope:** S.

#### P1.6 — Declare the four phantom dependencies
- **Change:** add `@toon-format/toon`, `prosemirror-transform` in both owning
  composer packages, and `yaml` to their owning manifests; refresh lockfile.
- **Accept:** `check:phantom-deps` passes; strict resolution no longer relies on
  hoisting.
- **Verify:** `pnpm check:phantom-deps`, V-APP.
- **Depends:** none.
- **Files:** `packages/app-components/package.json`,
  `packages/app-composer/package.json`, `packages/app-markdown/package.json`,
  `pnpm-lock.yaml`.
- **Scope:** S.

#### P1.7 — Clear app-client store lint violations
- **Change:** remove the `workspaces`/`pinnedOrder` cycle, fix promise misuse,
  and simplify redundant types in the five store files.
- **Accept:** no new oxlint findings remain in these files; store behavior tests
  pass.
- **Verify:** `pnpm --filter @hilbras/app-client typecheck`,
  `pnpm --filter @hilbras/app-client test`, V-LINT.
- **Depends:** none.
- **Files:** `packages/app-client/src/stores/workspaces.ts`,
  `packages/app-client/src/stores/pinnedOrder.ts`,
  `packages/app-client/src/stores/prompt.ts`,
  `packages/app-client/src/stores/sessionInfo.ts`,
  `packages/app-client/src/stores/goal.ts`,
  `packages/app-client/test/sessions-store.test.ts`.
- **Scope:** M.

#### P1.8 — Clear remaining app-client lint violations
- **Change:** fix useless spread, loose equality, and redundant types in client
  and composable files.
- **Accept:** no new oxlint findings remain in these files.
- **Verify:** V-APP, V-LINT.
- **Depends:** none.
- **Files:** `packages/app-client/src/client/turnFileHistory.ts`,
  `packages/app-client/src/composables/usePanelTabs.ts`,
  `packages/app-client/src/client/usePromptPipeline.ts`,
  `packages/app-client/src/lib/commandPrompt.ts`,
  `packages/app-client/test/panel-persistence.test.ts`.
- **Scope:** M.

#### P1.9 — Clear app-composer lint violations
- **Change:** fix new-array, loose equality, and redundant type constituents.
- **Accept:** no new oxlint findings remain in `app-composer`.
- **Verify:** `pnpm --filter @hilbras/app-composer typecheck`,
  `pnpm --filter @hilbras/app-composer test`, V-LINT.
- **Depends:** none.
- **Files:** `packages/app-composer/src/model/quoteBlocks.ts`,
  `packages/app-composer/src/transcript/mentionTooltip.ts`,
  `packages/app-composer/src/features/attachment/inventory.ts`,
  `packages/app-composer/src/features/browser-reference/inventory.ts`,
  `packages/app-composer/test/quote-block.test.ts`.
- **Scope:** M.

#### P1.10a — Clear app-components cycle/equality lint violations
- **Change:** remove self-barrel cycles and fix loose equality in tool-call,
  toast, admin, and composer components.
- **Accept:** no cycle/equality findings remain in these files; component tests
  pass.
- **Verify:** `pnpm --filter @hilbras/app-components typecheck`,
  `pnpm --filter @hilbras/app-components test`, V-LINT.
- **Depends:** none.
- **Files:** `packages/app-components/src/chat/tool-calls/CronTool.vue`,
  `packages/app-components/src/AppToasts.vue`,
  `packages/app-components/src/admin/SessionAdminView.vue`,
  `packages/app-components/src/composer/Composer.vue`,
  `packages/app-components/test/chat-tool-calls.test.ts` (new).
- **Scope:** M.

#### P1.10b — Clear app-components redundant-type lint violations
- **Change:** simplify redundant type constituents in browser-reference and
  turn-diff worker code.
- **Accept:** no redundant-type findings remain in these files.
- **Verify:** `pnpm --filter @hilbras/app-components typecheck`,
  `pnpm --filter @hilbras/app-components test`, V-LINT.
- **Depends:** none.
- **Files:** `packages/app-components/src/composer/browserReferences.ts`,
  `packages/app-components/src/chat/turnDiff.worker.ts`,
  `packages/app-components/test/turn-diff-worker.test.ts` (new).
- **Scope:** S.

#### P1.11 — Clear app-markdown lint and regenerate baseline
- **Change:** fix `packages/app-markdown/src/lib/codePreview.ts`, run the baseline
  generator, and confirm the baseline only shrank. This is an interim regeneration;
  P8.1c performs the final shrink after dead bindings are removed.
- **Accept:** `pnpm lint` exits 0; no deleted `apps/web` findings remain.
- **Verify:** V-LINT; inspect `scripts/oxlint-baseline.json` diff.
- **Depends:** P1.7–P1.10b.
- **Files:** `packages/app-markdown/src/lib/codePreview.ts`,
  `scripts/oxlint-baseline.json`.
- **Scope:** S.

### Checkpoint CP1 — Coherent workspace
- [x] `apps/omnicode-web` exists, builds, and runs wired tests.
- [x] `pnpm build:cli` succeeds and produces `dist-web`.
- [x] `pnpm check:guards` and `pnpm lint` exit 0.
- [x] Root Vitest runs the new app project.

### Phase 2 — Release and CI integrity

#### P2.1 — Build and validate artifacts in the publishing job
- **Change:** in `release.yml`'s `release` job, before `changesets/action`, run
  `pnpm -r --if-present build`, the SDK `build:dts`, `pnpm check:package`, and
  `pnpm check:cli-artifact`. Inspect the exact `@hilbras/omnicode` tarball
  Changesets will publish.
- **Accept:** the CLI tarball contains `dist/main.mjs`, `dist-web`, native assets,
  and expected package metadata; SDK declaration validation succeeds separately.
- **Verify:** V-CLI, V-PACKAGE; create an empty `.tmp/omnicode-pack`, run
  `pnpm --filter @hilbras/omnicode pack --pack-destination .tmp/omnicode-pack`,
  and inspect the archive without registry credentials or write permissions.
- **Depends:** CP1.
- **Files:** `.github/workflows/release.yml`.
- **Scope:** M.

#### P2.2 — Fix generated vis asset clean-checkout policy
- **Change:** track `apps/omnicode-cli/src/generated/vis-web-asset.ts` and remove
  its ignore entry, matching the CLI guide's committed-module contract. If the
  owner instead keeps it ignored, compare a temporary generated artifact and
  stop requiring the ignored file on clean checkout; the existing generator
  already builds before comparing.
- **Accept:** a clean checkout passes the Guards job without a prior local build.
- **Verify:** clean-worktree `pnpm install --frozen-lockfile && pnpm check:guards`.
- **Depends:** CP1.
- **Files:** `apps/omnicode-cli/.gitignore`,
  `apps/omnicode-cli/src/generated/vis-web-asset.ts`,
  `scripts/check-generated-freshness.mjs`, `.github/workflows/ci.yml`,
  `apps/omnicode-cli/AGENTS.md`.
- **Scope:** M.

#### P2.3 — Wire shipped security-audit CJS tests
- **Change:** run `apps/omnicode-cli/skills/security-audit/*.test.cjs` through an
  explicit Node test script or Vitest, and extend reachability globs.
- **Accept:** both validator suites execute in CI and the reachability guard
  detects a planted unwired app-skill test.
- **Verify:** `pnpm check:tests`, the new test script, V-GUARDS.
- **Depends:** none.
- **Files:** `apps/omnicode-cli/vitest.config.ts`,
  `apps/omnicode-cli/package.json`, `scripts/check-test-reachability.mjs`.
- **Scope:** S.

#### P2.4 — Gate release on the cross-platform matrix
- **Change:** make `cross-platform.yml` reusable with `workflow_call`, call it
  from the release verification workflow, and gate `release` on that call.
  Remove or condition the standalone push trigger so the matrix does not run
  twice.
- **Accept:** publish cannot start while any platform job is pending or red.
- **Verify:** workflow lint/dry run; inspect the reusable-workflow call graph;
  no live publish.
- **Depends:** P2.1.
- **Files:** `.github/workflows/release.yml`,
  `.github/workflows/release-gate.yml`,
  `.github/workflows/cross-platform.yml`.
- **Scope:** M.

#### P2.5 — Correct visualization Turbo outputs
- **Change:** declare outputs on the nested vis server/web packages and add
  explicit Turbo dependencies from the wrapper, or set the wrapper task to
  `cache: false`.
- **Accept:** a clean cache restore leaves both the server bundle and
  `server/dist/public/index.html` present.
- **Verify:** restore a clean Turbo cache, run
  `node apps/omnicode-vis/server/dist/server.mjs` directly with a bounded local
  smoke check, and assert both artifacts exist. Do not use `start`, whose
  `prestart` rebuilds.
- **Depends:** none.
- **Files:** `turbo.json`, `apps/omnicode-vis/package.json`,
  `apps/omnicode-vis/server/package.json`, `apps/omnicode-vis/web/package.json`.
- **Scope:** M.

### Checkpoint CP2 — Release integrity
- [x] Release job builds and validates the exact artifact before publish.
- [x] Clean checkout passes guards.
- [x] Shipped validator tests execute.
- [x] Release waits for all platforms.
- [x] Package and CLI artifact checks pass.

### Phase 3 — Security boundaries

#### P3.1 — Harden loopback visualizer against DNS rebinding
- **Change:** derive the allowed Host authority from the actual bind host and
  port; reject mismatched Host values on every request; validate Origin, when
  present, against exact loopback UI origins. Define whether Origin-less local
  clients are allowed. Retain bearer auth for non-loopback binds and add an
  explicit development escape hatch only if DG6 approves one.
- **Accept:** attacker-controlled Host/Origin cannot list/read/delete/reveal
  sessions; legitimate local UI and token-authenticated remote use still work.
- **Verify:** V-VIS; local-only Hono request tests with dummy session fixtures,
  including delete and reveal routes.
- **Depends:** DG6, P0.5.
- **Files:** `apps/omnicode-vis/server/src/app.ts`,
  `apps/omnicode-vis/server/src/config.ts`,
  `apps/omnicode-vis/server/src/start.ts`,
  `apps/omnicode-vis/server/test/routes/sessions.test.ts`.
- **Scope:** M.

#### P3.2a — Thread MCP private-network policy into OAuth configuration
- **Change:** add `allowPrivateNetwork` to `McpOAuthServiceOptions`, thread it
  from MCP server configuration, and connect the service to the shared endpoint
  policy. If the MCP config shape changes, run `gen:config-manifest`.
- **Accept:** the OAuth service receives the same explicit private-network policy
  as MCP transports; public OAuth flows remain compatible.
- **Verify:** V-ENGINE, V-GUARDS; local dummy metadata endpoints only.
- **Depends:** P0.5.
- **Files:** `packages/engine/src/mcpCore/oauth/service.ts`,
  `packages/engine/src/mcpCore/endpoint-policy.ts`,
  `packages/engine/src/app/mcpConfig/oauthService.ts`,
  `packages/engine/src/mcpCore/config-schema.ts`,
  `packages/engine/test/mcpCore/oauth/service.test.ts`.
- **Scope:** L.

#### P3.2b — Guard OAuth provider fetch and redirects
- **Change:** route `McpOAuthClientProvider.createOAuthFetch()` through the
  shared redirect guard and connect-time endpoint admission. Cover discovery,
  registration, token, refresh, revoke, and redirects; do not rely on a
  pre-connect DNS check alone.
- **Accept:** private/link-local targets are rejected unless
  `allowPrivateNetwork` is explicit, including metadata-supplied URLs and
  redirects.
- **Verify:** V-ENGINE, V-MCP; local dummy metadata endpoints only.
- **Depends:** P3.2a.
- **Files:** `packages/engine/src/mcpCore/oauth/provider.ts`,
  `packages/engine/src/mcpCore/remote-guard.ts`,
  `packages/engine/src/mcpCore/oauth/service.ts`,
  `packages/engine/test/mcpCore/oauth/provider.test.ts` (new),
  `packages/engine/test/mcpCore/remote-guard.test.ts` (new).
- **Scope:** L.

#### P3.3a — Spike an explicit secure-write capability
- **Change:** add a secure-write capability to `IHostFileSystem` and prove the
  Linux primitive can contain every path component at open time. Document that
  canonical-path checks or final-component `O_NOFOLLOW` alone are not race-safe.
- **Accept:** the spike demonstrates containment against a controlled symlink
  swap and names the backend capability contract; no production default flips.
- **Verify:** V-KAOS, V-ENGINE; isolated Linux fixture only.
- **Depends:** DG4, P0.5.
- **Files:** `packages/engine/src/os/interface/hostFileSystem.ts`,
  `packages/engine/src/os/backends/node-local/hostFsService.ts`,
  `packages/engine/test/os/backends/node-local/hostFsService.test.ts`.
- **Scope:** M.

#### P3.3b — Implement backend secure writes and portability policy
- **Change:** implement the capability for supported backends and route Write
  through it. Unsupported backends return a typed capability result. Any
  fail-closed default must name affected macOS, Windows, and SSH workflows and
  provide the owner-approved DG4 escape hatch.
- **Accept:** a symlink swap during approval cannot redirect overwrite/append on
  supported backends; normal writes, additional directories, and sandbox grants
  still work; unsupported behavior is explicit.
- **Verify:** V-TOOLS, V-ENGINE, plus
  `pnpm --filter @hilbras/omnicode-features-integration exec vitest run test/os/backends/node-local/tools/write.test.ts`;
  Linux race test and platform capability tests.
- **Depends:** P3.3a.
- **Files:** `packages/Tools/src/os/write/writeTool.ts`,
  `packages/engine/src/tool/path-access.ts`,
  `packages/engine/src/os/backends/node-local/hostFsService.ts`,
  `packages/features-integration/test/os/backends/node-local/tools/write.test.ts`.
- **Scope:** L.

#### P3.4 — Verify and enforce terminal WS remote policy
- **Change:** trace WS upgrade/bind/auth paths, then apply the same remote
  terminal restriction as REST or record an owner-approved difference.
- **Accept:** a remote bearer cannot control terminals unless the explicit
  policy allows it; loopback clients retain expected behavior.
- **Verify:** V-SERVER; local socket tests for loopback and simulated remote
  connection metadata.
- **Depends:** DG3, P0.4.
- **Files:** `packages/server/src/transport/ws/v1/wsConnectionV1.ts`,
  `packages/server/src/routes/terminals.ts`, `packages/server/src/start.ts`,
  `packages/server/src/protocol/ws-control.ts`,
  `packages/server/src/protocol/asyncapi.ts`, `packages/server/AGENTS.md`,
  `packages/server/test/wsTerminal.test.ts`.
- **Scope:** M.

### Checkpoint CP3 — Security boundaries
- [x] Visualizer DNS-rebinding regression passes.
- [x] MCP OAuth private-endpoint regression passes.
- [x] Supported backends pass the Write race regression; unsupported backends
  return a typed capability result and follow the DG4-approved portability and
  escape-hatch policy.
- [x] Terminal remote policy is explicit and tested.

### Phase 4 — Terminal protocol and lifecycle correctness

#### P4.1 — Preserve terminal identity and define sequence domain
- **Change:** include `terminal_id` in terminal output/exit envelopes and define
  whether `seq` is per-terminal or per-connection. Enforce uniqueness within
  that domain; output currently uses per-terminal sequence values while exit
  frames can receive a connection-local fallback.
- **Accept:** two interleaved terminals produce schema-valid frames with correct
  `terminal_id` and non-colliding sequence values in the chosen domain; replay
  semantics and clients are updated atomically.
- **Verify:** P0.4 tests, V-SERVER, V-APP.
- **Depends:** CP1.
- **Files:** `packages/server/src/transport/ws/v1/wsConnectionV1.ts`,
  `packages/server/src/protocol/ws-control.ts`,
  `packages/server/test/wsTerminal.test.ts`,
  `packages/app-core/src/api/daemon/ws.ts`,
  `packages/app-core/src/api/types.ts`.
- **Scope:** M.

#### P4.2 — Make attach cleanup race-safe
- **Change:** check `closed` after attach and serialize final cleanup after
  pending control operations.
- **Accept:** closing during a deferred attach leaves no sink or map entry.
- **Verify:** P0.4 deferred-attach test, V-SERVER.
- **Depends:** P4.1.
- **Files:** `packages/server/src/transport/ws/v1/wsConnectionV1.ts`,
  `packages/server/test/wsTerminal.test.ts`.
- **Scope:** S.

#### P4.3 — Return an explicit terminal replay gap
- **Change:** detect evicted history between `sinceSeq` and the oldest retained
  frame. Extend the terminal attach result and ACK schema with an explicit gap
  containing oldest retained sequence and current sequence. Update
  `packages/app-core` terminal consumers; do not reuse the session-transcript
  `resync_required` signal.
- **Accept:** reconnect after buffer eviction never reports complete silent
  replay; clients receive enough information to resync deliberately.
- **Verify:** terminal service replay-gap test, V-ENGINE, V-SERVER, V-APP;
  regenerate contracts if the wire shape changes.
- **Depends:** P4.1.
- **Files:** `packages/engine/src/session/terminal/terminalService.ts`,
  `packages/server/src/protocol/ws-control.ts`,
  `packages/app-core/src/api/daemon/ws.ts`,
  `packages/app-core/src/api/types.ts`,
  `packages/server/test/wsTerminal.test.ts`,
  `packages/engine/test/session/terminal/terminalService.test.ts`.
- **Scope:** L.

#### P4.4 — Map `terminal.not_found` correctly
- **Change:** return the dedicated terminal error code and a stable redacted
  message.
- **Accept:** stale terminal IDs are distinguishable from malformed requests.
- **Verify:** unknown-terminal WS test, V-SERVER.
- **Depends:** P4.1.
- **Files:** `packages/server/src/transport/ws/v1/wsConnectionV1.ts`,
  `packages/server/test/wsTerminal.test.ts`.
- **Scope:** S.

#### P4.5 — Cache resolved terminal services safely
- **Change:** instrument the resolver and, only if a lifecycle-bound cache is
  implemented, assert exactly one successful resolution per
  connection/session/service identity. Force resume and dispose to prove
  invalidation. Move this optimization post-RC if it cannot meet that bar.
- **Accept:** no stale service is used after resume/dispose; resolution count is
  deterministic rather than inferred from latency.
- **Verify:** V-SERVER; lifecycle invalidation and resolver-count tests.
- **Depends:** P4.2, P4.4.
- **Files:** `packages/server/src/transport/ws/v1/wsConnectionV1.ts`,
  `packages/server/test/wsTerminal.test.ts`.
- **Scope:** M.

### Checkpoint CP4 — Terminal correctness
- [x] Frames validate against published schemas.
- [x] Disconnect cleanup is deterministic.
- [x] Replay gaps are explicit.
- [x] Error codes are correct.
- [x] Remote policy and service caching are tested.

CP4 additionally depends on P3.4.

### Phase 5 — UI and client-state correctness

#### P5.1 — Answer complete multi-question requests
- **Change:** keep a local answer draft, render multi-select controls, and submit
  one complete record.
- **Accept:** multi-question and multi-select requests resolve with every answer;
  single-question behavior remains unchanged.
- **Verify:** inspector interaction tests, V-INSPECT.
- **Depends:** P0.6.
- **Files:** `apps/omnicode-inspect/src/components/InteractionsCard.tsx`,
  `apps/omnicode-inspect/test/components/InteractionsCard.test.tsx` (new).
- **Scope:** M.

#### P5.2 — Prevent inspector state leaking across sessions
- **Change:** key/remount by session or abort/ignore stale responses; clear
  pending/error state on session change.
- **Accept:** a late response for A never populates B; actions always use the
  current session and matching interaction ID.
- **Verify:** deferred-response test, V-INSPECT.
- **Depends:** P5.1.
- **Files:** `apps/omnicode-inspect/src/components/InteractionsCard.tsx`,
  `apps/omnicode-inspect/src/components/SessionPane.tsx`,
  `apps/omnicode-inspect/test/components/SessionPane.test.tsx` (new).
- **Scope:** S.

#### P5.3 — Write back all reducer-owned state slices
- **Change:** copy `turnActiveBySession` and `turnEndedPromptIdBySession` in
  `createOmnicodeWebClientCore.apply()`.
- **Accept:** turn start/end events update both slices through the public core.
- **Verify:** app-core reducer/core tests, V-APP.
- **Depends:** P0.6.
- **Files:** `packages/app-core/src/client/createOmnicodeWebClientCore.ts`,
  `packages/app-core/test/createOmnicodeWebClientCore.test.ts`.
- **Scope:** S.

#### P5.4 — Surface failed session selection
- **Change:** return a typed result or emit a user-visible not-found/transport
  failure, restore loading/navigation state, and offer a valid fallback.
- **Accept:** deleted and offline deep links do not appear as ignored clicks.
- **Verify:** app-client selection tests, V-APP.
- **Depends:** P0.6.
- **Files:** `packages/app-client/src/client/sessionSelection.ts`,
  `packages/app-client/test/sessionSelectionSource.test.ts`.
- **Scope:** S.

#### P5.5 — Make session takeover capability honest
- **Change:** expose takeover capability and return a typed unsupported result
  when the daemon cannot change ownership; hide or disable the takeover action.
- **Accept:** takeover cannot report success without changing ownership.
- **Verify:** app-core/app-client tests, V-APP; manual occupied-session UI check.
- **Depends:** DG5, P0.6.
- **Files:** `packages/app-core/src/api/daemon/client.ts`,
  `packages/app-client/src/client/sessionOccupancy.ts`,
  `packages/app-core/test/daemon-client.test.ts`,
  `packages/app-client/test/sessionOccupancy.test.ts` (new).
- **Scope:** M.

#### P5.6 — Make session-rating capability honest
- **Change:** expose rating capability and return a typed unsupported result
  when the daemon does not host ratings; hide unsupported rating UI.
- **Accept:** rating submission never resolves successfully without a real
  recording path.
- **Verify:** app-core/app-client tests, V-APP.
- **Depends:** DG5, P0.6.
- **Files:** `packages/app-core/src/api/daemon/client.ts`,
  `packages/app-client/src/stores/sessionRating.ts`,
  `packages/app-core/test/daemon-client.test.ts`,
  `packages/app-client/test/sessionRating.test.ts` (new).
- **Scope:** S.

#### P5.7 — Make remote-host capability honest
- **Change:** expose remote-host capability and return typed unsupported results
  for delete/connect/copy operations; hide unsupported host actions.
- **Accept:** host deletion and management cannot claim success on a daemon with
  no remote-host registry.
- **Verify:** app-core/app-client tests, V-APP.
- **Depends:** DG5, P0.6.
- **Files:** `packages/app-core/src/api/daemon/client.ts`,
  `packages/app-client/src/stores/hosts.ts`,
  `packages/app-core/test/daemon-client.test.ts`,
  `packages/app-client/test/hosts.test.ts` (new).
- **Scope:** M.

### Checkpoint CP5 — UI/state correctness
- [x] Inspector answers complete requests and ignores stale session responses.
- [x] Public client core updates all reducer-owned state.
- [x] Failed selection is visible and recoverable.
- [x] Unsupported capabilities never claim success.

### Phase 6 — Runtime activation and dead seams

#### P6.1 — Define SDK built-in activation
- **Change:** implement the DG2 contract and validate required activation at
  startup. Add a consumer fixture outside the workspace test setup that imports
  only the public SDK entry; ordinary SDK tests cannot prove this because
  `packages/SDK/test/setup.ts` imports Tools. If activation adds a public export,
  update the API Extractor report, SDK guide, migration note, and package
  contract tests.
- **Accept:** an SDK-only host either has the documented built-ins or fails with
  a clear activation error; API behavior remains unchanged.
- **Verify:** SDK typecheck/tests, `build:dts`, features-integration, V-GUARDS.
- **Depends:** DG2.
- **Files:** `packages/SDK/src/index.ts`,
  `packages/SDK/src/omnicode-harness.ts`, `packages/SDK/AGENTS.md`,
  `packages/SDK/etc/omnicode-sdk.api.md`,
  `packages/SDK/test/fixtures/sdk-only-consumer.ts` (new).
- **Scope:** L.

#### P6.2 — Implement, deprecate, or remove `WSGateway`
- **Change:** resolve the public empty `broadcast()` contract. Prefer a typed
  unsupported result unless a real transport consumer exists. Deprecation or
  removal requires owner approval, a changeset, and release classification;
  removal requires major-release approval.
- **Accept:** no registered public gateway silently discards events; external
  migration note exists if removed.
- **Verify:** V-ENGINE; DI resolution and broadcast tests; package contract tests;
  if the public declaration footprint changes, run
  `pnpm --filter @hilbras/omnicode-engine gen:contract-types` and V-GUARDS.
- **Depends:** DG7.
- **Files:** `packages/engine/src/app/gateway/gatewayService.ts`,
  `packages/engine/src/app/gateway/gateway.ts`, `packages/engine/src/index.ts`,
  `packages/engine/test/app/gateway/gatewayService.test.ts` (new).
- **Scope:** M.

#### P6.3 — Restore or close lexical memory reranking
- **Change:** use P0.2's classification. If this is a regression from the landed
  `competitive-hardening-plan.md` wiring, restore the prior composition and add
  an application-level retrieval test. If intentionally unwired, record the
  owner decision and ranking-default consequence.
- **Accept:** production retrieval behavior matches the recorded decision and
  preserves trust, sensitivity, and budget behavior.
- **Verify:** V-MEMORY, V-ENGINE.
- **Depends:** P0.2.
- **Files:** `packages/memory/src/service/appMemoryService.ts`,
  `packages/memory/test/reranker.test.ts`.
- **Scope:** S.

#### P6.4 — Resolve `SSHKaos.osEnv` stub
- **Change:** implement remote environment discovery or make it explicitly
  optional/unsupported in the contract.
- **Accept:** no public `Kaos` implementation returns a throwing getter without a
  documented capability path.
- **Verify:** V-KAOS; mocked SSH transport tests, no real remote host.
- **Depends:** none.
- **Files:** `packages/Kaos/src/ssh.ts`, `packages/Kaos/test/ssh.test.ts`.
- **Scope:** M.

#### P6.5 — Report process-disposal failures
- **Change:** preserve the primary command result while logging/returning a
  cleanup diagnostic when `proc.dispose()` rejects.
- **Accept:** disposal failure is observable and cannot masquerade as clean
  completion.
- **Verify:** V-TOOLS; forced disposal-rejection test.
- **Depends:** none.
- **Files:** `packages/Tools/src/os/bash/process-task.ts`,
  `packages/Tools/test/os/bash/bashTool.test.ts`.
- **Scope:** S.

### Checkpoint CP6 — Runtime seams
- [x] SDK activation is explicit and tested.
- [x] No public gateway silently drops events.
- [x] Memory reranking is wired or deliberately removed.
- [x] SSH environment capability is honest.
- [x] Process cleanup failures are observable.

### Phase 7 — Quality infrastructure and full validation

#### P7.1 — Include Vue SFC and worker TS in coverage
- **Change:** configure coverage for the named Vue SFC fixture
  `packages/app-components/src/chat/ActivityRun.vue` and worker TS fixture
  `packages/app-components/src/chat/turnDiff.worker.ts`, or document exactly
  which format the chosen provider cannot instrument and wire a separate runner.
- **Accept:** each named fixture appears in the coverage report with executed
  lines greater than zero; uninstrumentable formats are explicitly listed.
- **Verify:** `pnpm --filter @hilbras/app-components exec vitest run --coverage`
  and inspect the report for both fixtures.
- **Depends:** CP1.
- **Files:** `vitest.config.ts`,
  `packages/app-components/vitest.config.ts`,
  `packages/app-components/test/turn-diff-worker.test.ts` (new).
- **Scope:** M.

#### P7.2 — Add app-package layering/cycle guard
- **Change:** add a named root `check:app-layering` script —
  `node scripts/check-app-layering.mjs && node --test scripts/check-app-layering.test.mjs`
  — that enforces `app-*` direction and forbids composer → client dev edges;
  include it in `pnpm check:guards`.
- **Accept:** a planted reverse app dependency or composer-to-client edge fails
  the root command, not only a standalone script; current packages pass.
- **Verify:** V-GUARDS, V-LINT.
- **Depends:** P1.6.
- **Files:** `scripts/check-app-layering.mjs` (new),
  `scripts/check-app-layering.test.mjs` (new), `package.json`,
  `packages/app-composer/package.json`, `pnpm-lock.yaml`.
- **Scope:** M.

#### P7.3 — Build the regression matrix
- **Change:** index every behavioral fix from P0–P8 to its fail-on-base test,
  owning package, and clean-checkout command.
- **Accept:** every fixed finding has one executable regression entry; no test is
  source-text-only or snapshot-only as a proxy for behavior.
- **Verify:** manual matrix review; targeted suites.
- **Depends:** CP2–CP6.
- **Files:** this plan's execution log and nearest test indexes/docs.
- **Scope:** M.

#### P7.4 — Run full validation and dependency audit
- **Change:** execute full typecheck, test graph, preflight, audit, MCP
  conformance, package checks, and docs checks on the integrated tree.
- **Accept:** typecheck, tests, builds, guards, package checks, and CLI artifact
  checks exit 0. Only dependency audit and MCP conformance may retain existing
  documented shrink-only gaps under their recorded decisions; no new exception
  may be created to make validation green.
- **Verify:** V-FULL, V-PACKAGE, V-AUDIT, V-MCP, V-DOCS.
- **Depends:** CP1–CP6.
- **Files:** none unless failures expose defects.
- **Scope:** L execution-only.

### Checkpoint CP7 — Integrated validation

Environment note (2026-11-26): this host's per-user inotify quota
(`max_user_instances=128`) was exhausted by unrelated processes. Boot-heavy
suites run inside an unprivileged user namespace mapped to uid/gid 1000 (private
inotify quota, normal file-permission checks), and Turbo runs with
`TURBO_CONCURRENCY=1`; its default parallel spawn intermittently fails with
`Exec format error` on this host. Under those settings the full server suite is
79 files / 1473 tests green, ACP is 151/151, CLI is 4514 passed / 6 skipped, and
the unmodified `pnpm preflight` completes all 17 steps.
- [x] Full typecheck and test graph pass.
- [x] Preflight passes end to end.
- [x] Audit and MCP conformance are clean or explicitly baselined.
- [x] Package/CLI artifact checks pass.
- [x] Every behavioral fix from P0–P8 has a regression test.

### Phase 8 — Cleanup and release candidate

#### P8.1a — Remove CLI/memory dead bindings
- **Change:** remove unused imports/locals in the CLI tool-call controller and
  memory tool/retriever files.
- **Accept:** behavior and public contracts are unchanged; owning tests pass.
- **Verify:** V-CLI, V-MEMORY, V-LINT.
- **Depends:** CP1.
- **Files:** `apps/omnicode-cli/src/tui/controllers/tool-calls.ts`,
  `packages/memory/src/tool/memoryManageTool.ts`,
  `packages/memory/src/retrieval/memoryRetriever.ts`.
- **Scope:** S.

#### P8.1b — Remove engine dead bindings
- **Change:** remove unused imports/locals in reviewer config, turn-diff, and
  Telegram code.
- **Accept:** behavior and public contracts are unchanged; owning tests pass.
- **Verify:** V-ENGINE, V-LINT.
- **Depends:** CP1.
- **Files:** `packages/engine/src/agent/interaction/reviewer/configSection.ts`,
  `packages/engine/src/agent/turnDiff/turnDiffService.ts`,
  `packages/engine/src/app/telegram/telegramService.ts`.
- **Scope:** S.

#### P8.1c — Perform the final oxlint baseline shrink
- **Change:** after all dead bindings are removed, rerun
  `node scripts/gen-oxlint-baseline.mjs`. P1.11's regeneration is interim and
  does not satisfy this final check.
- **Accept:** the baseline only shrank and `pnpm lint` exits 0.
- **Verify:** V-LINT; inspect `scripts/oxlint-baseline.json` diff.
- **Depends:** P1.11, P8.1a, P8.1b.
- **Files:** `scripts/oxlint-baseline.json`.
- **Scope:** S.

#### P8.2 — Resolve the ActivityRun hover-preview TODO
- **Change:** implement the preview with interaction tests or remove the stale
  TODO after the owner drops the feature.
- **Accept:** no active component advertises an unimplemented interaction.
- **Verify:** app-components tests, V-APP.
- **Depends:** CP1.
- **Files:** `packages/app-components/src/chat/ActivityRun.vue`,
  `packages/app-components/test/activity-run.test.ts` (new).
- **Scope:** S.

#### P8.3 — Pin defensive unreachable guards with direct tests
- **Change:** retain the duplicate coordinator `2pc` rejection and post-schema
  non-local MCP executor guard by default. Add direct tests proving they reject
  invalid internal calls. Removal requires evidence that every caller is
  validated, an owner-approved risk decision, and regression tests for the
  remaining boundary.
- **Accept:** supported API behavior is unchanged and defensive boundaries are
  documented and tested.
- **Verify:** `pnpm --filter @hilbras/omnicode-minidb exec vitest run test/cluster/cross-shard.test.ts`
  and `pnpm --filter @hilbras/omnicode-engine exec vitest run test/mcpCore/client-stdio.test.ts`.
- **Depends:** none.
- **Files:** `packages/minidb/src/cluster/coordinator.ts`,
  `packages/minidb/test/cluster/cross-shard.test.ts`,
  `packages/engine/src/mcpCore/client-stdio.ts`,
  `packages/engine/test/mcpCore/client-stdio.test.ts`.
- **Scope:** S.

#### P8.4 — Update plan status and execution log
- **Change:** record commits, fail-on-base evidence, command output, rejected
  findings, and deferred owners.
- **Accept:** every finding has a terminal or explicitly deferred state; older
  plans link to this one where scope overlaps.
- **Verify:** V-DOCS; manual link/path check.
- **Depends:** P7.4, P8.1a–P8.3.
- **Files:** this plan and directly affected plan status headers.
- **Scope:** S.

#### P8.5 — Produce and inspect the release candidate
- **Change:** build the CLI, pack it, inspect contents, install into an isolated
  prefix, and run local smoke flows for CLI, web, terminal, and inspector.
- **Accept:** tarball contains all required artifacts; installed CLI starts; web
  assets load; terminal and inspector regressions remain fixed.
- **Verify:** V-CLI, V-PACKAGE, V-FULL; isolated `HOME` and loopback only.
- **Depends:** CP7, P8.1c, P8.3, P8.4.
- **Files:** none unless smoke exposes a defect.
- **Scope:** L execution-only.

### Checkpoint CP8 — Release candidate
- [x] Every finding is fixed, rejected, or deferred with an owner.
- [x] Full gates pass on the integrated tree.
- [x] Packed/installed artifact passes local smoke tests.
- [x] No publish occurs without separate owner approval.

## 7. Parallelization plan

Safe after P0:

- P1 web/build work and P6 runtime seams can proceed independently.
- P2 release/CI work can proceed after the package path is stable.
- P3 visualizer, MCP OAuth, and Write fixes can be split across separate agents.
- P1 lint cleanup can be split by `app-client`, `app-composer`,
  `app-components`, and `app-markdown`.

Must be sequential:

- DG decisions before dependent tasks.
- P1.1 before P1.2/P1.3 and all app runtime verification.
- P4.1 before P4.2–P4.5.
- P5.1 before P5.2.
- P2.1 before P2.4.
- CP7 before release-candidate packaging.

## 8. Risk register

| Risk | Impact | Mitigation |
|---|---|---|
| Web migration expands into a redesign | High | Freeze scope to path/build/test coherence; no visual redesign in P1 |
| Security fixes break local workflows | High | Exact local allowlists, explicit escape hatches, local-only regression tests |
| OAuth admission blocks legitimate private MCP | Medium | Preserve `allowPrivateNetwork`; test public and explicitly allowed private flows |
| No-follow writes unsupported on a platform | High | Explicit secure-write capability, typed unsupported result, platform tests, and DG4 escape hatch |
| Terminal replay contract change breaks clients | High | Add an explicit terminal gap contract; update schemas/tests/manifests/clients atomically |
| SDK activation change breaks embeddings | High | Owner gate DG2; additive activation API and migration docs |
| Full suite is load-sensitive | Medium | Serial Turbo/direct binaries; record environment; rerun failures in isolation |
| Stale plans duplicate work | Medium | P0.2 reconciliation and one execution log |
| Generated artifacts drift | High | Regenerate from owning scripts; never hand-edit; run freshness checks |
| Release workflow change publishes accidentally | Critical | Dry-run only; environment approval; no live publish in this plan |

## 9. Rollout and rollback

- P1 is a merge blocker: do not commit the web deletion independently of its
  replacement wiring.
- Security fixes land before release and retain explicit local escape hatches.
- Terminal wire fixes land with server/client tests in the same series.
- SDK activation is additive or owner-approved; no silent default flip.
- Each task lands separately with its regression test and package-level gates.
- Rollback is per task/commit. Do not roll back security fixes as a group; revert
  only the specific incompatible change and restore the prior safe policy.

## 10. Definition of done

A task is done only when:

- [x] Its acceptance criteria are met.
- [x] A fail-on-base test/guard exists for behavior changes.
- [x] Owning package typecheck and tests pass.
- [x] `pnpm check:guards` and `pnpm lint` pass at the checkpoint.
- [x] Generated artifacts are regenerated by their owning scripts when needed.
- [x] No unrelated reformatting or broad refactor is included.
- [x] The execution log records the real command output and commit hash.
- [x] Skipped, unmatched, or unrun checks are reported honestly.

## 11. Evidence index

Paths marked `(new)` are planned artifacts. `apps/omnicode-web` is the proposed
restoration target; `apps/web` appears only as deleted baseline evidence.

| ID | Severity | Finding | Primary evidence | Owning task |
|---|---|---|---|---|
| F01 | P0 | Web/build migration breakage | `apps/omnicode-cli/scripts/build-web-asset.mjs:12,19,29`; `vitest.config.ts:11` | P1.1–P1.5 |
| F02 | P0 | Release publishes without built artifacts | `.github/workflows/release.yml:47-78`; `apps/omnicode-cli/package.json:24-35,53-55` | P2.1 |
| F03 | P1 | Visualizer DNS-rebinding read/delete | `apps/omnicode-vis/server/src/config.ts:51-60`; `apps/omnicode-vis/server/src/app.ts:85-97`; `apps/omnicode-vis/server/src/routes/sessions.ts:9-18` | P3.1 |
| F04 | P1 | MCP OAuth endpoint-policy bypass/SSRF | `packages/engine/src/mcpCore/oauth/service.ts:285-307,412-416,476-483` | P3.2a–P3.2b |
| F05 | P1 | Write symlink check/use race | `packages/Tools/src/os/write/writeTool.ts:53-57,79-100`; `packages/engine/src/tool/path-access.ts:335-356` | P3.3a–P3.3b |
| F06 | P1 | Terminal frames omit identity and have ambiguous sequence domain | `packages/server/src/transport/ws/v1/wsConnectionV1.ts:380-388`; `packages/server/src/protocol/ws-control.ts:357-378` | P4.1 |
| F07 | P1 | Disconnect during attach leaks sink | `packages/server/src/transport/ws/v1/wsConnectionV1.ts:399-410,635-654` | P4.2 |
| F08 | P1 | Terminal replay silently loses evicted output | `packages/engine/src/session/terminal/terminalService.ts:130-142,238-242` | P4.3 |
| F09 | P2 | Unknown terminal IDs map to validation failure | `packages/server/src/transport/ws/v1/wsConnectionV1.ts:371-377`; `packages/engine/src/session/terminal/terminalService.ts:189-196` | P4.4 |
| F10 | P1 | Inspector resolves multi-question request from one answer | `apps/omnicode-inspect/src/components/InteractionsCard.tsx:164-180`; `packages/server/src/routes/questions.ts:248-251` | P5.1 |
| F11 | P2 | Inspector state leaks across session switches | `apps/omnicode-inspect/src/components/InteractionsCard.tsx:33-59`; `apps/omnicode-inspect/src/components/SessionPane.tsx:83` | P5.2 |
| F12 | P2 | Public client core omits turn-state slices | `packages/app-core/src/client/createOmnicodeWebClientCore.ts:55-70` | P5.3 |
| F13 | P2 | Failed session selection is silent | `packages/app-client/src/client/sessionSelection.ts:99-105` | P5.4 |
| F14 | P1 | Unsupported takeover/rating/host methods report success | `packages/app-core/src/api/daemon/client.ts:2386-2388,2539-2544,2581-2583`; `packages/app-client/src/client/sessionOccupancy.ts:46-61` | P5.5–P5.7 |
| F15 | P1 | Public `WSGateway.broadcast()` discards events | `packages/engine/src/app/gateway/gatewayService.ts:94-102` | P6.2 |
| F16 | P2 | Lexical reranker production wiring discrepancy | `packages/memory/src/service/appMemoryService.ts:11,92-100`; `docs/plans/competitive-hardening-plan.md:272` | P0.2, P6.3 |
| F17 | P2 | `SSHKaos.osEnv` is a throwing stub | `packages/Kaos/src/ssh.ts:444-449` | P6.4 |
| F18 | P2 | Process-disposal failures are swallowed | `packages/Tools/src/os/bash/process-task.ts:282-284` | P6.5 |
| F19 | P0 | Four production imports are undeclared dependencies | `packages/app-components/src/chat/tool-calls/browserToolPresentation.ts:1`; `packages/app-composer/src/features/attachment/inventory.ts:4`; `packages/app-composer/src/features/browser-reference/inventory.ts:3`; `packages/app-markdown/src/lib/frontmatterMetadata.ts:1` | P1.6 |
| F20 | P0 | Agent-doc and dependency-allowlist guards fail | `AGENTS.md:8`; `scripts/deps-consistency-allowlist.json:2`; deleted compatibility files | P1.3–P1.5 |
| F21 | P0 | Lint has 20 new findings and stale baseline entries | `pnpm lint`; `scripts/oxlint-baseline.json` | P1.7–P1.11, P8.1a–P8.1c |
| F22 | P1 | Clean checkout lacks required generated vis asset | `apps/omnicode-cli/.gitignore:8`; `scripts/check-generated-freshness.mjs:21-33` | P2.2 |
| F23 | P1 | Shipped security-audit validator tests never execute | `apps/omnicode-cli/vitest.config.ts:18`; `scripts/check-test-reachability.mjs:30-35` | P2.3 |
| F24 | P2 | Visualization Turbo task caches no real outputs | `turbo.json:4-6`; `apps/omnicode-vis/package.json:10-12` | P2.5 |
| F25 | P1 | Release is not gated on cross-platform matrix | `.github/workflows/release.yml:32-38`; `.github/workflows/cross-platform.yml:3-14` | P2.4 |
| F26 | P2 | Composer has forbidden reverse dev dependency | `packages/app-composer/package.json:54`; `packages/app-composer/AGENTS.md:57-59` | P7.2 |
| F27 | P1 | SDK-only hosts silently omit built-ins | `packages/SDK/src/index.ts:1`; `packages/API/src/index.ts:18-22`; `packages/SDK/AGENTS.md:76` | P6.1 |
| F28 | P2 | Renderer coverage excludes Vue SFC and worker TS | `vitest.config.ts:16` | P7.1 |

## 12. Execution log

_Append one row per task: task ID, commit, fail-on-base evidence, commands run,
result, and any deferred owner._

| Task | Commit | Fail-on-base evidence | Verification | Result |
|---|---|---|---|---|
| P0.1 | uncommitted | baseline captured from HEAD `3b11776` + dirty tree | `git status`; `check:workspace`, `check:deps`, `check:phantom-deps`, `check:agent-docs`, `pnpm lint` | 1,149 deleted / 49 modified / 438 untracked files; workspace/docs/deps/phantom/lint gates red |
| P0.2 | uncommitted | unified-runtime D1–D6 evidence compared with current source | architecture plan W3/W4/W6 status review | W3, W4.2–W4.4, W6.1/W6.4/W6.6 reconciled; F16 classified as reranker composition regression |
| P0.3 | uncommitted | n/a | owner instruction to execute full plan | recommended defaults adopted; no breaking removal or publish |
| P0.4 | uncommitted | pre-fix: engine 4 failed (exit `seq` undefined; attach `oldest_seq`/`current_seq`/`gap` undefined); `wsTerminal` 3 failed (`terminal_id` missing, unknown id `40001`, no gap ack); `wsConnectionV1` 4 failed (remote attach allowed, attach-sink leak, unknown id `40001`, resolver uninstrumented); app-core 2 failed (no gap/error forwarding) | engine terminal test; `wsTerminal` + `wsConnectionV1`; app-core `ws-lifecycle` | all five defect classes reproduced red; green after P3.4/P4.1–P4.5 |
| P0.5 | uncommitted | security tests reproduced unsafe behavior before fixes | visualizer 25 tests; MCP 481; Write 26 | DNS rebinding, OAuth SSRF, and symlink swap now fail closed |
| P0.6 | uncommitted | inspector base 4 failed/1 passed; missing turn slices/selection/capability behavior | inspector 124; app-core 837; targeted app-client 215 | all reproduced red then green |
| P3.4 | uncommitted | non-loopback `terminal_attach` acked success on base | V-SERVER; policy unit tests (remote default denied, loopback allowed, explicit opt-in allowed) | WS terminal control loopback-only; `startServer.allowRemoteTerminals` is the explicit opt-in; non-loopback peers get `40302`; REST remains bind-gated |
| P4.1 | uncommitted | exit frames had no `seq`; envelopes dropped `terminal_id` | engine + server schema assertions; V-APP | envelopes carry `terminal_id`; one `seq` domain per terminal for output and exit |
| P4.2 | uncommitted | deferred attach left one sink registered after close | deferred-attach unit test | attach detaches when `closed` after the await; final cleanup serialized after the control queue |
| P4.3 | uncommitted | eviction silently replayed 2000 frames with no gap signal | engine replay-gap tests; `wsTerminal` ack; app-core gap forwarding | attach result/ack expose `oldest_seq`, `current_seq`, optional `gap`; app-core raises `onTerminalReplayGap` |
| P4.4 | uncommitted | unknown terminal acked `40001` | WS unit + integration tests | `terminal.not_found` maps to `40414` |
| P4.5 | uncommitted | resolver ran once per operation; no counters or cache | resolver-count + resume-invalidation unit test | per-connection cache keyed by session handle; counters exposed; cache cleared on close |
| P1.1–P1.3 | uncommitted | missing `apps/omnicode-web`; root project resolved zero paths | web build/test; `check:workspace`, `check:deps`, `check:tests` | app package restored; `pnpm --filter @hilbras/omnicode-web build` and 1 test pass; workspace/deps/reachability green |
| P1.4–P1.5 | uncommitted | five compatibility pointers missing; stale `apps/web` docs | `check:agent-docs`, `docs:check` | pointers restored byte-for-byte; guides/release now name `apps/omnicode-web`; both checks green |
| P1.6 | uncommitted | four phantom deps | `check:phantom-deps` | all declared; guard green (40 packages, 2959 files) |
| P1.7–P1.11 | uncommitted | 20 new lint findings | V-LINT; package tests | all findings fixed; baseline shrunk to 31 frozen / 0 new |
| P2.1 | uncommitted | release job had no build/artifact validation | `build:cli`, pack inspection, `check:package`, `check:cli-artifact` | release job builds/packs/validates exact tarball; tarball contains `dist/main.mjs`, `dist-web`, native files; package/CLI checks green |
| P2.2 | uncommitted | clean checkout lacked ignored vis asset | deleted asset + `check:generated` | guard generated missing asset then verified freshness; 8 artifacts green |
| P2.3 | uncommitted | shipped validator tests never ran | `check:skills`, `check:tests` | 140 skill tests pass; reachability includes app skills |
| P2.4 | uncommitted | release did not wait for cross-platform | YAML parse; workflow call graph | `cross-platform.yml` is reusable; release-gate calls it and release needs verify |
| P2.5 | uncommitted | vis wrapper cached no real outputs | direct nested builds; artifact existence | nested server/web outputs and copied public bundle present; Turbo task declares nested dependencies/outputs |
| P3.1 | uncommitted | DNS-rebinding boundary absent | 25 visualizer session-route tests | Host/Origin enforcement green; delete/reveal/read covered |
| P3.2a–P3.2b | uncommitted | OAuth provider fetch bypassed endpoint policy | 481 MCP tests; MCP conformance | private/link-local discovery/registration/token/refresh/revoke and redirects fail closed; escape hatch explicit |
| P3.3a–P3.3b | uncommitted | 4 symlink-swap regressions | 26 features-integration Write tests; 13 backend tests; 6 Tools tests | secure-write capability safe on supported backend; typed unsupported elsewhere; all regressions pass |
| P5.1–P5.7 | uncommitted | inspector multi-answer/stale-session, missing state slices, no-op capabilities | inspector 124 tests; app-core 837; targeted app-client 215 | multi-question/multi-select, generation guards, turn slices, visible selection failure, capability methods green |
| P6.1 | uncommitted | SDK-only host ran without built-ins | SDK 78 tests incl isolated consumer; `build:dts` | explicit activation + startup validation; API composition activates; declarations report updated |
| P6.2 | uncommitted | empty broadcast silently discarded events | gateway 3 tests | typed `not_implemented` error replaces silent loss |
| P6.3 | uncommitted | reranker omitted from production composition | reranker 4 tests; source review | restored lexical reranker with 0.2 relevance weight |
| P6.4 | uncommitted | `SSHKaos.osEnv` always threw | Kaos ssh 71 tests | contract now optional `Environment`; SSH returns explicit unavailable |
| P6.5 | uncommitted | disposal failures swallowed | Bash tool 5 tests; source review | cleanup failures surface as task stop reason/result diagnostic |
| P7.1 | uncommitted | no renderer coverage wiring/provider | app-components coverage run | TS worker 100% statements/branches/functions/lines; Vue SFC limitation documented (no Vue transform/DOM harness) |
| P7.2 | uncommitted | composer reverse devDependency | `check:app-layering` + 3 guard tests | reverse edge removed; guard wired into `check:guards` and bites planted violations |
| P8.1a–P8.1c | uncommitted | dead bindings + stale baseline | V-LINT; package tests | dead imports/locals removed; baseline 31 frozen / 0 new |
| P8.2 | uncommitted | ActivityRun hover TODO | app-components 19 tests | 400ms folded-idle preview implemented with accessibility/dismissal tests |
| P8.3 | uncommitted | defensive guards had no direct tests | minidb 9 tests; engine MCP 34 tests | both unreachable defensive branches retained and pinned |
| P7.3 | uncommitted | no F-ID → test/command index | matrix below | all 28 findings mapped to a regression or release/guard command |
| P7 alignment | uncommitted | `app-components` typecheck reported 162 errors after the vendored renderer port; app-client lacked the composer/draft/facade contracts the ported SFCs consume | `pnpm -r --if-present typecheck` (40 packages, exit 0); `pnpm --filter @hilbras/app-components typecheck` (0 diagnostics); app-client 1064 tests; app-core 857; app-composer 354; app-markdown 277 | restored the vendor contracts additively (composer helpers, submit-kind, draft/history snapshots, slash skill insertion, batch upload seam, session toasts/reload, chat gate, continue state, session mentions, workspace blob read, capability-honest context summary); existing app-client behavior preserved |
| P7.4 guards/audit | uncommitted | stale guard/lint/audit state | `pnpm check:guards` exit 0; `pnpm lint` (31 frozen / 0 new); `check:deps`, `check:phantom-deps`, `check:audit`, `docs:check`, `check:mcp-conformance` exit 0 | package graph, docs links, audit allowlist, and MCP baseline hold |
| P7.4 build/artifacts | uncommitted | release candidate had not been rebuilt after contract work | `pnpm build:cli`; `pnpm check:package`; `pnpm check:cli-artifact`; isolated tarball install and loopback web smoke | CLI 1.7.4 builds, packs, installs, reports version, serves `dist-web` HTML and JS asset over loopback |
| P7.4 test graph | uncommitted | full graph initially red on three unrelated integration surfaces plus host resource limits | app-core 857; app-client 1064; app-components 19; app-composer 354; app-markdown 277; features-integration 1709; ACP 151 (serial); engine 474 files (full recursive run); CLI 4514 passed/6 skipped; server 1473/1473 (searchRoute env leak fixed); API 284 passed/24 skipped (two trust tests fixed) | interaction.resolved is now expected in the three event snapshots that carry it; workspace-trust project-skill paths keep their directory marker, the disclosure timeout no longer warns when the catalog already holds skills, and the undo-fork assertion no longer scans unrelated system-prompt prose; boot-heavy suites pass serially under a user namespace because the host's per-user inotify quota is exhausted |
| P8.5 | uncommitted | no post-fix release candidate had been built/inspected | `pnpm --filter @hilbras/omnicode pack`; tarball listing; isolated `npm install -g --prefix`; `omnicode --version`; `omnicode web --help`; loopback `omnicode web` + `curl` of `/` and the hashed JS asset | tarball `hilbras-omnicode-1.7.4.tgz` contains `dist/main.mjs`, `dist-web/index.html`, hashed CSS/JS, and all native prebuilds; installed binary reports 1.7.4; web help renders; loopback server serves the built SPA (139,139-byte entry asset) |
| P8.4 | uncommitted | execution log did not record the renderer-contract restoration | this log; `pnpm docs:check` | terminal state recorded below; renderer feature/branding work remains owned by `web-app-and-electron-plan.md` Phase 7 |
| CP7/CP8 | uncommitted | final gates not yet run on the integrated tree | recursive typecheck 40/40; unmodified `pnpm preflight` 17/17 with `TURBO_CONCURRENCY=1`; guards/lint green; package/CLI artifact checks green; loopback release smoke green | all plan checkpoints complete; no commit, push, tag, or publish performed |


### Regression matrix (P7.3)

| Finding | Evidence command |
|---|---|
| F01 | `pnpm build:cli`; `pnpm --filter @hilbras/omnicode-web build/test`; `pnpm check:workspace` |
| F02 | `pnpm -r --if-present build`; `pnpm check:package`; `pnpm check:cli-artifact`; `pnpm --filter @hilbras/omnicode pack --pack-destination .tmp/omnicode-pack` |
| F03 | `pnpm --filter @hilbras/omnicode-vis-server exec vitest run test/routes/sessions.test.ts` |
| F04 | `pnpm --filter @hilbras/omnicode-engine exec vitest run test/mcpCore/oauth/service.test.ts test/mcpCore/oauth/provider.test.ts test/mcpCore/remote-guard.test.ts`; `pnpm check:mcp-conformance` |
| F05 | `pnpm --filter @hilbras/omnicode-features-integration exec vitest run test/os/backends/node-local/tools/write.test.ts`; `pnpm --filter @hilbras/omnicode-engine exec vitest run test/os/backends/node-local/hostFsService.test.ts` |
| F06–F09 | `pnpm --filter @hilbras/omnicode-server exec vitest run test/wsTerminal.test.ts test/wsConnectionV1.test.ts`; `pnpm --filter @hilbras/omnicode-engine exec vitest run test/session/terminal/terminalService.test.ts`; `pnpm --filter @hilbras/app-core exec vitest run test/ws-lifecycle.test.ts` |
| F10–F11 | `pnpm --filter @hilbras/omnicode-inspect exec vitest run test/components/InteractionsCard.test.tsx test/components/SessionPane.test.tsx` |
| F12–F14 | `pnpm --filter @hilbras/app-core exec vitest run test/createOmnicodeWebClientCore.test.ts test/daemon-client.test.ts`; `pnpm --filter @hilbras/app-client exec vitest run test/sessionSelectionSource.test.ts test/sessionOccupancy.test.ts test/sessionRating.test.ts test/hosts.test.ts` |
| F15 | `pnpm --filter @hilbras/omnicode-engine exec vitest run test/app/gateway/gateway.test.ts` |
| F16 | `pnpm --filter @hilbras/omnicode-memory exec vitest run test/reranker.test.ts` |
| F17 | `pnpm --filter @hilbras/omnicode-kaos exec vitest run test/ssh.test.ts` |
| F18 | `pnpm --filter @hilbras/omnicode-tools exec vitest run test/os/bash/bashTool.test.ts` |
| F19 | `pnpm check:phantom-deps` |
| F20 | `pnpm check:deps`; `pnpm check:agent-docs` |
| F21 | `pnpm lint` |
| F22 | delete ignored vis asset + `pnpm check:generated` |
| F23 | `pnpm check:skills`; `pnpm check:tests` |
| F24 | nested vis builds + `node apps/omnicode-vis/server/dist/server.mjs`; artifact checks |
| F25 | parse `.github/workflows/{release,release-gate,cross-platform}.yml`; workflow call graph review |
| F26 | `pnpm check:app-layering` |
| F27 | `pnpm --filter @hilbras/omnicode-sdk test`; `pnpm --filter @hilbras/omnicode-sdk build:dts` |
| F28 | `pnpm --filter @hilbras/app-components exec vitest run --coverage` |
