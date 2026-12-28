# TUI lower chrome — editor band, footer, activity pane

Status: implemented 2026-12-22 (`crates/tui/src/footer.rs`, `chrome.rs`, `chrome_welcome.rs`,
`render.rs`, `app.rs`). Verified with PTY viewport captures (pre-trust, post-trust, mid-turn).

## Footer (`crates/tui/src/footer.rs`, old `FooterComponent`)

- F1. Line 1 slots in old order: permission badge (only `Ask When Needed` / `Never Ask`,
  warning + bold), model (`provider/model` + ` thinking` / ` thinking: <effort>` when the
  effort is not `off`), shortened cwd (`~`, `…/last/3/segments`), git branch when inside a
  repo.
- F2. Right side: fixed `ctrl+o expand|collapse` hint (only when collapsible detail exists,
  `textDim`) followed by ` | ` and the rotating weighted tip (`textMuted`), or just the tip.
  The tip is never dropped: the pair is used when it fits, otherwise the primary tip is
  clipped with a trailing `…`. The whole row is then clamped to the footer width so ratatui
  cannot wrap it (wrapping used to shift the footer and hide the mode badge).
- F3. Line 2: transient hint (`Press Ctrl+C again to exit`) in warning bold on the left and
  the context readout on the right, formatted exactly as the old `formatContextStatus`:
  `context: <ceil%>% (<trim used>/<trim max>)` when `[model].context_window` is set and prompt
  tokens have been reported, `context: <ceil%>%` when only a ratio is known, otherwise plain
  `context: 0%`. Percentages are ceiled so any non-zero usage shows at least 1% (clamped to
  100); token counts use the old `formatTokenCount` (`950`, `12.3k`, `200k`, `1.2M`, `.0`
  trimmed, whole `k` at ≥ 100k). Prompt tokens come from `assistant_message` `usage`
  (`input_tokens + cache_read_tokens`) into `AppState.context_tokens`; the window comes from
  `[model].context_window` (default 0 = unknown).
- F4. Both lines are laid out inside the one-cell gutter (old `GutterContainer(1,1)`), so the
  text starts one column in and the footer spans `width - 2`.

## Editor band (`crates/tui/src/chrome.rs`)

- E1. The band is composed at `width - 2` and prefixed with one space, matching the old gutter.
  The box is `╭─…─╮` / `│ > draft │` / `╰─…─╯` with continuation rows `│   …`.
- E2. The border turns `primary` while the draft starts with `/` (old
  `updateEditorBorderHighlight`).
- E3. The slash popup renders inside the same box (`WrappingSelectList` geometry: `→` pointer,
  12–32 column primary field, 2-line wrapped descriptions, `(n/total)` counter).
- E4. The editor cursor is offset by the band's one-cell gutter.

## Welcome box (`crates/tui/src/chrome_welcome.rs`)

- W1. Full-width rounded box (`╭`/`╰` + `─` × width-2) with one blank padding row top and
  bottom, laid out in the one-cell gutter.
- W2. Wide terminals (inner ≥ 52) stack the tall wordmark, `Welcome to Omnicode!`, and the
  dim hint; narrow terminals place the compact two-line logo beside title/hint.
- W3. Info rows use bold-dim labels: `Directory:`, `Session:`, `Model:`, `Version:`; the model
  row is warning-coloured while no model is configured. No `MCP:` row unless configured.

## Activity pane (`crates/tui/src/motion.rs`)

- A1. Hidden while idle or while an approval panel is open; otherwise one blank spacer row and
  the spinner row.
- A2. Modes match the old set: `Waiting`/`Tool` use the moon frames with no label;
  `Thinking` uses the braille frames with `Working…` in `primary`.
- A3. The rotating working tip is appended as ` · Tip: <tip>` in `textDim`, clipped to the
  available width (the tip is dropped when it cannot fit).

## Trust gate

- T1. `Trust this folder?` is mounted as the editor band (old `mountEditorReplacement`), not a
  full-screen takeover: the welcome box and transcript stay visible above it.
- T2. Trusting closes the band without appending a `Trusted folder:` transcript line.

## Context section (`crates/tui/src/context_cmd.rs`, old `commands/context.ts` + `status-panel.ts`)

- C1. `/context` with no args shows the selected model's window (`200k tokens` or
  `No context window declared`) and current usage; `/context <size>` parses
  `200000`, `200k`, `1M`, underscores and decimals and writes
  `[model].context_window` to `config.toml` (message: `Context window for <alias> set
  to 200k tokens. Compaction and the usage meter follow it.`); `/context reset` clears it.
  Invalid input reports the old error copy.
- C2. `/status` ends with the old "Context window" section: a 20-cell progress bar
  (`█`/`░`), right-aligned `%`, and `(used / max)` when a window is declared, or
  `<tokens> used  (no context window declared — set one with /context)`.
- C3. Ratio severity thresholds match the old `ratioSeverity` (≥0.5 warn, ≥0.85 danger).
- C4. Context window auto-resolution (`crates/tui/src/model_limits.rs`, old `models-dev.ts`
  `limit.context`): the compact `provider -> model -> context` map from models.dev is
  cached at `<home>/cache/models-dev-limits.json`. The terminal loop refreshes it in the
  background when missing or older than 24 h (never in tests); lookup tries the provider's
  own entry, `provider/model` stripping, a bare-model suffix match, then any provider
  (handling OpenRouter `:free`/`:thinking` suffixes and upstream re-listings). The window
  resolves at app start, on model change, and on the first turn when no
  `[model].context_window` is declared — so `context: N% (used/max)` works with zero
  configuration. When a provider omits `usage`, prompt+output tokens fall back to a
  char-based estimate (~4 chars/token) of the transcript's user/assistant/thinking/tool
  text. Reported usage counts `input_tokens + cache_read_tokens + output_tokens`.
