# 0032 — Native Rust GPU desktop app (implementation notes)

Status: **planned (Wave 4, W4-01..04)** · Stack decision: **Rune** (`specs/0032A-desktop-stack.md`)
· App: new `apps/desktop/` (own Cargo workspace, excluded from the root workspace) · Owner tasks:
W4-01 skeleton, W4-02 chat/transcript/composer/markdown/diff, W4-03 dialogs/panels/terminal/settings,
W4-04 updater/packaging/memory guard/release gate.

## Decision recorded

W2-20 spike (`specs/0032A-desktop-stack.md`) compared Rune, GPUI and egui/eframe+wgpu on the same
demo and selected **Rune** (`anomalyco/rune`, MIT) pinned to
`rev = "81485f63ea61d5a818ba020873cd4478aef8242e"`, with GPUI `0.3.0` then egui/eframe `0.38.1`
as fallback triggers. The spike remains excluded under `apps/desktop-spike/`; no production code
imports it. `scripts/desktop-spike-report.mjs` is the reproducible metric harness and baseline
record (Linux/Xvfb/llvmpipe, 2026-12-30):

- Rune: 52.3 ms cold start wall / 48.9 ms first frame; idle 54.6 MB / active 81.2 MB RssAnon;
  40.2 fps scroll on software Vulkan; 55.0 MB raw / 43.8 MB stripped binary; MIT.
- egui: 246.1 ms cold / 239.1 ms first; 40.0/41.1 MB; 52.8 fps; 28.1/20.4 MB; MIT OR Apache-2.0.
- GPUI: 295.0 ms cold / 289.3 ms first; 47.4/48.2 MB; 21.3 fps; 40.3/30.4 MB; Apache-2.0.

All three demos passed functional sanity checks (window, virtualized 10k list, streaming
markdown, typed input, click/scroll, embedded PNG, a11y features compiled). The spike noted
three open gates: 60 fps was not proven on a software rasterizer, live AT-SPI/IME composition
was not exercised, and Wayland/macOS/Windows builds were not run (X11 Linux only).

## Architecture (implementation target)

```
apps/desktop/ (own Cargo workspace; excluded from root)
  app/        window, tray, menu, single-instance, deep links, window state, updater, logging
  state/      explicit state machines per domain (connection, streaming, send/queue/steer,
              dialogs, focus, tabs, approval, question, plan, quit, update, animation, retry)
  ui/         semantic theme tokens, widgets, keymap, markdown/code renderer, diff view,
              virtual list; Rune framework calls isolated behind small adapter modules
  session/    transcript projection from protocol events (tool cards, thinking, compaction,
              goal, todo, queue)
  panels/     providers/models, MCP, skills, plugins, sessions, settings, usage/context, tasks,
              memory, connectors, terminal
  terminal/   VT cell grid attached to 0054 persistent PTY
  client/     daemon client (UDS/loopback + WS/SSE); starts embedded daemon sidecar if needed
  updater/    Ed25519-signed manifest, channels, staged rollout, atomic swap, rollback
```

- Backend is the daemon client: single writer and shared sessions with TUI/web. If no daemon is
  running, start one as a child (`omnicode daemon` hidden subcommand); never write session files
  directly from the UI process.
- Rust owns state, markdown, diff, highlighting, terminal grid, image decode, theme tokens
  (shared palette with TUI/web), i18n (EN/ZH first). No webview/browser engine in baseline.
- Explicit state machines only: one `enum State` with data per variant and a pure
  `step(&mut State, Event) -> Effects`; timers/async completions are events.
- `#![forbid(unsafe_code)]` in UI/app crates; platform/FFI isolated to the framework/platform
  boundary; no production dependency on `apps/desktop-spike`.

## Requirements summary (from plan 16-desktop §6)

- **R1** 0032A decision recorded; prototype meets budgets (≤100 MB idle, ≤200 MB active,
  ≤150 ms first frame, ≤500 ms cold start, 60 fps) — Linux spike baseline above; hardware GPU
  and per-OS validation are W4-01/W4-04 gates.
- **R2** Native window opens (no browser/webview), connects to daemon (starts sidecar if
  needed), lists sessions.
- **R3** Streaming turns, tool cards, thinking, compaction, goal/todo/queue, markdown/code/diff
  render and replay.
- **R4** Composer slash popup, attachments, `!` shell, steer/queue, plan toggle, model/effort.
- **R5** Approvals/questions/plan review dialogs round-trip with keyboard shortcuts and
  feedback.
- **R6** Panels above work against daemon routes; terminal pane works through 0054 PTY; replay
  reattaches.
- **R7** Memory/startup guard passes in CI on Linux (Xvfb with documented software-renderer
  allowance); manual report for macOS/Windows; no budget regressions.
- **R8** Updater signature/staged/rollback; deep links, single instance, tray/menu/window
  state; redacted logs.
- **R9** Release artifact gate (stripped, SBOM, signed); packaging scripts build all targets;
  Linux Xvfb smoke.
- **R10** State-machine pure-step tests; projection/formatting tests; offscreen render fixture
  snapshots; ≤400 lines/file; clippy `-D warnings`, fmt, guards.

## Implementation notes (as of W2-20 / 2026-12-30)

- **No production desktop crate exists yet.** `apps/desktop` is created by W4-01; the only
  desktop code in the repository is the excluded spike under `apps/desktop-spike/`.
- **W4-01 must start from the Rune pin** in `specs/0032A-desktop-stack.md`: add
  `rune = { git = "https://github.com/anomalyco/rune", rev = "81485f63ea61d5a818ba020873cd4478aef8242e", default-features = false, features = [full-runtime, text-full, text-edit, text-selection, embedded-fonts, virtual-list, png, x11, accessibility, a11y-tree, cpu-boot, retained-paint, json, ...] }`
  (exact feature list after trimming unused Rune features), commit the desktop `Cargo.lock`,
  and keep framework calls behind adapter modules so API churn does not leak into state/session
  layers. Rune's spike manifest enabled the `x11` feature only; W4-01 must build and smoke-test
  a native Wayland session as well as X11 (Rune has no plain `wayland` feature flag).
- **A11y/IME gates to close first.** Spike compiled a11y features and wired row roles/labels
  (GPUI `aria_label`/`aria_selected`, Rune keyed list items, egui AccessKit defaults) but did
  not dump a live AT-SPI tree or drive CJK IME composition. W4-01 needs a live tree check and
  manual IME smoke (composition, preedit, caret, commit) on Linux and macOS.
- **Perf guard.** Extend/adapt `scripts/desktop-spike-report.mjs` into
  `scripts/desktop-guard.mjs` (or a Rust perf binary in the workspace) for CI: scripted long
  transcript + streaming + scroll, Xvfb software-renderer allowance, real RssAnon/Private WS/
  phys_footprint sampling, no faking. Validate 60 fps on hardware GPU before claiming R1
  performance; on llvmpipe the spike measured Rune 40.2 fps (egui 52.8, GPUI 21.3).
- **Release/build gates.** Rune clean release build is heavy (28 min, ~2 GB RSS on one job);
  cache `target`, pin the toolchain, strip and profile features (spike: 55.0 MB raw / 43.8 MB
  stripped vs egui 20.4 MB stripped; eventual packaging target ≤~25 MB compressed app binary).
  Run transitive license/SBOM (`cargo deny`/SBOM) and Ed25519 updater/release checks in W4-04;
  `cargo-deny`/`cargo-audit` were not installed on the spike host.
- **Fallback trigger.** If Rune blocks W4-01/W4-02 on API instability or fails the hardware
  GPU/60 fps gate after one design iteration, switch to GPUI `=0.3.0` (or egui/eframe `=0.38.1`
  for size/memory) without changing state/projection layers; re-run the spike demo checks as
  acceptance evidence and record the change in `.tmp/STACK.md` + this spec.
- **Memory guardrails** (for W4-01 onward): virtualize transcript/lists, bound caches with
  byte/entry caps + eviction hysteresis, box cold fields, intern strings, `Arc` shared
  catalogs, compile-time `size_of` locks, avoid persistent backdrop blur on macOS, coalesce
  output frames, narrow per-frame systems, background reclaim at rest, no unbounded logs.
- **Security** (for W4-01 onward): no Node/Chromium/ASAR/webview at startup; release binaries
  stripped with SBOM and signed updater manifest (Ed25519, staged rollout, atomic swap,
  rollback); secrets stay in daemon/auth store, log/crash redaction; allowlisted external URLs;
  no arbitrary file access outside user-chosen paths and daemon fs routes.

## Traceability

- Decision record + numbers: `specs/0032A-desktop-stack.md`.
- Spike source and harness: `apps/desktop-spike/README.md`, `scripts/desktop-spike-report.mjs`.
- Task cards: W4-01..04 in `.tmp/plan/20-task-index.md` (local tracker) and archived
  `.tmp/plan/archive/16-desktop.md` (behavior reference only; no copied code).
