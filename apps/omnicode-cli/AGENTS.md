# apps/omnicode-cli Development Guide

This file only contains rules local to `apps/omnicode-cli`. For cross-repo rules, see the root `AGENTS.md`.

> **Writing or modifying the TUI?** Use the `write-tui` skill (`.agents/skills/write-tui/SKILL.md`). It covers the architecture orientation, where new features go, test placement, theme mechanics, and the dialog interaction/visual spec (`DESIGN.md`). This file keeps only the map, boundaries, and hard constraints.

## TUI File Layout

`apps/omnicode-cli` is the terminal UI / CLI app. The entry chain is:

`src/main.ts` -> `src/cli/commands.ts` -> `src/cli/run-shell.ts` -> SDK `OmnicodeHarness` -> `src/tui/omnicode-tui.ts`

Main directories:

- `src/constant/`: non-copy constants shared by CLI/TUI — product, protocol, paths, terminal control, updates, and so on.
- `src/cli/`: command-line arguments, subcommands, and CLI startup.
- `src/cli/channels.ts`: composes the channel runtime for a CLI host — reads `<home>/channels.json`, loads durable session bindings, bridges bound conversations to harness sessions, and forwards buffered assistant output back to the channel. Started from `run-shell` and stopped on TUI exit; no-op when no channel config exists.
- `src/tui/`: the interactive terminal UI.
- `src/tui/omnicode-tui.ts`: the `OmnicodeTUI` coordinator — wires state, layout, editor, session, SDK events, and dialogs together, and dispatches slash-command handlers. Heavy logic is delegated to `controllers/`, not accumulated here.
- `src/tui/tui-state.ts`: `TUIState`, `createTUIState`, `createInitialAppState` — the single global UI-state shape.
- `src/tui/controllers/`: independently-testable responsibilities — `session-event-handler` (SDK event routing), `streaming-ui` (streaming render), `session-replay` (resume/replay), `tasks-browser`, `editor-keyboard`, `auth-flow`.
- `src/tui/commands/`: slash command definitions, parsing, ordering, and dynamic skill command generation.
- `src/tui/components/`: pi-tui components, organized by UI type.
- `src/tui/constant/`: non-copy constants reused across TUI modules — symbols, terminal sequences, render sizing, streaming-arg match rules, and so on.
- `src/tui/components/chrome/`: persistent UI chrome — footer, todo panel, welcome, loader, device code.
- `src/tui/components/dialogs/`: selectors, approval panels, question popups, and settings popups that temporarily replace the editor.
- `src/tui/components/editor/`: the custom input box and the file mention provider.
- `src/tui/components/media/`: image, diff, code highlight, and other media displays.
- `src/tui/components/messages/`: message blocks in the transcript — assistant, user, tool call, thinking, usage, subagent, and so on.
- `src/tui/components/panes/`: right-side / activity-area panes such as the activity pane and queue pane.
- `src/tui/reverse-rpc/`: the adapter layer that bridges SDK approval/question callbacks to the UI.
- `src/tui/theme/`: themes, color tokens, style helpers, terminal-background detection, and the pi-tui markdown theme.
- `src/tui/utils/`: TUI-only utility functions.
- `src/utils/`: app-wide utilities — clipboard, git, history, image, process, usage, and so on.

## Module Responsibilities

- `cli` only interprets command-line input, assembles startup arguments, and invokes the TUI. Do not put TUI interaction logic into the CLI.
- `OmnicodeTUI` coordinates; it does not accumulate complex business rules. New logic that can be tested independently should be split into `controllers`, `commands`, `components`, `reverse-rpc`, or `utils` first.
- `controllers` own the heavy, independently-testable slices (event routing, streaming render, session replay, tasks browser, editor keyboard, auth). Event-routing and rendering logic belong here, not on the `OmnicodeTUI` class.
- `commands` only owns slash-command declaration, parsing, and the parsed-result types. The actual execution can be dispatched from `OmnicodeTUI`, but complex logic should continue to sink downward.
- `components` only handle presentation and local interaction; they must not call the SDK directly, and must not read or write session state directly.
- `reverse-rpc` converts SDK approval/question requests into the data shape a UI panel/dialog needs, and converts the user's choice back into an SDK response.
- `theme` is the single source of truth for colors and styles. Components must not bypass the theme system and use chalk named colors directly.
- `utils` holds utility functions with no UI-state dependency. Logic that needs `TUIState` or a component instance must not live under app-level `src/utils`.
- `apps/omnicode-cli` may only use core capabilities through `@hilbras/omnicode-sdk`. Do not import engine packages directly in app code.

## TUI Coding Conventions

- Do not over-encapsulate, especially for one- or two-line functions — do not introduce a two-layer wrapper, just inline.
- Functions with no state / UI side effects do not belong as private methods on the `OmnicodeTUI` class; put them in external utils.
- Constants must live in the corresponding `constant` directory; they must not be scattered through component or logic code.
- Inside `handleInput(data)`, when comparing a printable character (letter, digit, space, punctuation), it is **forbidden** to write literal comparisons such as `data === 'q'`. With the Kitty keyboard protocol enabled in terminals like VSCode, these keys are sent as CSI-u sequences (e.g. `\x1b[113u`), and a bare comparison will never match. Decode with `printableChar(data)` from `src/tui/utils/printable-key.ts` first, then compare; function keys continue to use `matchesKey(data, Key.*)`; control characters (codepoint < 32) may still be compared against the raw `data`. `test/tui/printable-key-guard.test.ts` enforces this in CI.

## Color Rules (normative)

The theme apply/switch mechanics live in the `write-tui` skill. The following rules are hard and guard-enforced:

- Do not use chalk named colors such as `chalk.red`, `chalk.cyan`, `chalk.white`, `chalk.gray`, `chalk.dim`, or `chalk.yellow` directly.
- If a component already has `colors`, use `chalk.hex(colors.<token>)(text)`.
- If a component already has `state.theme.styles` or styles passed in, prefer helpers such as `styles.error(text)`, `styles.dim(text)`.
- When new visual semantics have no token, first add a semantic field to `ColorPalette`, and fill in both `darkColors` and `lightColors`.
- In light themes, text tokens against a white background must be at least 4.5:1; borders and large chrome must be at least 3:1.
- Do not cache styled chalk functions at module top level. Theme switching must take effect within a single render, so styles must be generated on the render path from the current palette.
- Non-comment code must not contain chalk named colors such as `chalk.white`, `chalk.cyan`, `chalk.red`, `chalk.green`, `chalk.gray`, `chalk.yellow`, `chalk.blue`, `chalk.magenta`, `chalk.whiteBright`, or `chalk.blackBright`. `test/tui/chalk-named-color-guard.test.ts` enforces this in CI.

## Tests

`test/` mirrors `src/`. TUI behaviour is covered in-process under `test/tui/`;
`test/e2e/` holds the gated suites (`OMNICODE_E2E=1`, and `OMNICODE_E2E_REAL=1`
for the real-LLM smoke).

`test/e2e/pty-tui.e2e.test.ts` is the only suite that drives the app as a
terminal: it spawns the CLI through a PTY and checks the workspace trust gate
renders, that trusting it brings up the TUI, and that `/exit` leaves with code 0.
Two facts it pins, both surprising enough to be worth knowing before changing the
startup path:

- `Ctrl+C` does **not** exit the TUI (one or two presses leave the process
  running); `/exit` does. A test that waits for an exit after `Ctrl+C` will hang
  until its timeout.
- The built bundle cannot boot in this workspace: `node dist/main.mjs` dies with
  `ERR_UNSUPPORTED_TYPESCRIPT_SYNTAX` (workspace packages export TypeScript
  source, and Node's strip-only mode rejects parameter properties). The suite
  therefore runs the dev entry, `tsx src/main.ts`, exactly as
  `scripts/omnicode-dev.mjs` does.

Booting takes tens of seconds, so the suite is gated and waits for output
markers instead of sleeping.

```bash
OMNICODE_E2E=1 pnpm --filter @hilbras/omnicode exec vitest run test/e2e/pty-tui.e2e.test.ts
```

## Embedded vis web asset

`src/generated/vis-web-asset.ts` is generated, never edited: it holds the gzipped,
base64-encoded single-file build of `apps/omnicode-vis/web`, which the CLI serves for
its web surface. `scripts/build-vis-asset.mjs` is the owner, wired as the package
`prebuild`, so `pnpm --filter @hilbras/omnicode build` refreshes it first. The script
runs `VIS_SINGLEFILE=1 vite build` in the vis web package, reads the resulting
`apps/omnicode-vis/web/dist-single/index.html` (an untracked intermediate, ignored on
purpose), and writes the encoded asset.

It also takes `--check` (`pnpm --filter @hilbras/omnicode gen:vis-asset -- --check`):
it builds as usual, compares the encoding against the generated module, and exits
non-zero without writing when they differ. That is what `pnpm check:generated` runs.
The module is intentionally untracked; on a clean checkout the guard generates it
once if it is missing, then performs the same freshness comparison.

## Daemon-served chat web asset

`dist-web/` is the untracked build output of `apps/omnicode-web` and is what
`omnicode web` serves at `/` (via the server's `webAssetsDir`).
`scripts/build-web-asset.mjs` is the owner: it runs
`pnpm --filter @hilbras/omnicode-web run build` and copies
`apps/omnicode-web/dist` into `dist-web/`. It is part of the package `prebuild`
next to the vis asset, so `pnpm build:cli` produces both. The current app is a
minimal Vue shell over `packages/app-*`; the full renderer port is owned by
`docs/plans/web-app-and-electron-plan.md`. Do not add compatibility routes to
`packages/server` for this UI.

## General Coding Requirements

- The startup path before the workspace trust gate (`OmnicodeTUI.start()` -> `maybeRunWorkspaceTrustPrompt()`) must not spawn child processes by bare command name — on Windows, cmd.exe / CreateProcess resolve them from the current directory first, so a binary planted in an untrusted workspace would run before the user confirms trust. When an external command is unavoidable, resolve it with `resolveCommandPath` from `src/utils/process/resolve-command.ts`, which returns an absolute PATH hit and refuses matches inside the cwd.
- For optional object properties, pass `undefined` directly — do not use conditional spread.
- Optional object properties do not need to additionally allow `undefined` in the type.
- Internal methods with only a single parameter should not be turned into options objects just for stylistic uniformity.
- Except for a package's own `index.ts`, other `index.ts` files should prefer `export * from './module'`.
