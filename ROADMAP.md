# OmniCode roadmap

This is the forward-looking plan. [`FEATURES.md`](./FEATURES.md) records what
exists today; [`docs/plans/`](./docs/plans/) holds dated design records; owner
decisions D1–D9 in
[`docs/plans/decision-record.md`](./docs/plans/decision-record.md) remain binding.

Last reviewed: **2026-11-26**.

## Baseline

Shipped and gated:

- event-sourced sessions, replay, undo, fork, export, apply;
- agent loop with compaction, retries, goals, plan mode, and completion gating;
- built-in tools, subagents, skills, hooks, MCP, memory, cron, worktrees;
- CLI/TUI, local web daemon, ACP, SDK, inspector, visualizer;
- kernel/app layering guards, generated-freshness checks, full preflight.

The main incomplete product surface is the browser renderer, which currently
uses a minimal Vue shell over the shared `app-*` packages.

## Near term — finish the current migration

1. **Complete the web renderer port.** Wire the shared chat, sidebar, composer,
   panels, approvals, terminal, and settings surfaces into
   `apps/omnicode-web`; remove dead adapters; keep the daemon contract stable.
2. **Finish the visible branding pass.** Replace remaining vendor-facing strings
   and assets with OmniCode branding, keeping translation keys symmetrical.
3. **Close bilingual documentation drift.** Every `docs/en` page gets a
   structurally aligned `docs/zh` mirror; `docs:check` stays green.
4. **Release automation hardening.** Keep artifact build/pack/install checks in
   the release workflow; add signed provenance only through CI OIDC.
5. **Host-independent validation.** Make the boot-heavy suites reliable under
   default parallel workers, not only serial/namespaced runs.

Exit criteria: web UI is usable without the CLI for a normal session; docs parity
is enforced; a fresh checkout can build, test, pack, and install the release
candidate with one documented command.

## Next — graduate experimental surfaces

1. **Electron desktop shell.** Package the web renderer with native window,
   updater, deep links, and crash reporting, per
   `docs/plans/web-app-and-electron-plan.md`.
2. **Tower / teams / swarm.** Stabilize orchestration contracts, add failure and
   recovery tests, and decide which tools graduate into the default profile.
3. **Computer control.** Expand supported desktop backends, define permission
   boundaries for screen/input capture, and publish a capability matrix.
4. **Plugin marketplace.** Harden manifest verification, signatures, provenance,
   rollback, and offline behavior.
5. **Performance.** Reduce cold-start work, transcript memory, and large-session
   search latency; keep budgets in CI.
6. **Provider coverage.** Add protocol conformance tests for new wires instead of
   silent OpenAI-compatible fallbacks.

Exit criteria: desktop app ships; experimental orchestration has documented
failure modes; every platform-specific capability reports typed unsupported
results rather than failing mid-task.

## Later — expand the platform

1. **Mobile companion.** Decide between a thin remote-control client and a full
   native agent surface; do not revive the old mobile tree without that decision.
2. **Remote and multi-host execution.** Formalize host identity, transport
   security, and workspace routing beyond the current Remote Control tunnel.
3. **Team knowledge.** Session search, memory, artifacts, and source records
   become queryable across projects with explicit trust boundaries.
4. **Ecosystem.** Stable SDK extension points, plugin signing, and a public
   compatibility policy for client and wire contracts.
5. **Observability.** First-class traces, cost attribution, and replayable
   incident bundles across every surface.

## Explicit non-goals

These remain out of scope unless an owner decision changes them:

- a Nix/installer program;
- a userspace TCP stack;
- weakening MCP elicitation or endpoint admission;
- a speculative “curator” host surface;
- shipping Kimi-branded UI;
- silent fallbacks between provider protocols or unsupported capabilities.

## How work lands

- Every behavior change starts from the owning plan or issue and adds a
  regression test that fails on the base.
- Kernel changes follow [`AGENTS.md`](./AGENTS.md): layering, feature/tool
  registration, generated manifests, security invariants.
- Contract changes update the generated wire contract and API report in the same
  change.
- A flipped default needs a named loss, an escape hatch, and a migration note.
- Releases use Changesets and the release workflow; publishing needs separate
  owner approval.
