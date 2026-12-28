# TUI chat message rendering

Status: implemented 2026-12-22 (`crates/tui/src/markdown/`, `render.rs`, `agent_turn_projection.rs`).
Verified live via REA PTY `ev_77d6cbd6…` and `cargo nextest` (169 tests).

## Message rendering

- M1. **User messages** render a spacer, `  ❯ ` marker on the first line, bold
  strong text, continuation lines aligned under the text, wrapped to the
  available width.
- M2. **Assistant messages** render a spacer, `  ● ` marker on the first line,
  and Markdown content aligned after the marker. Streaming assistant deltas use
  the same renderer as finalized messages.
- M3. **Markdown** (`crates/tui/src/markdown/parse.rs`, `inline.rs`,
  `render.rs`) supports headings (`#`–`######`), paragraphs, fenced code blocks
  with language label, bullet and ordered lists, blockquotes, horizontal rules,
  simple tables, inline bold/italic/strikethrough/inline code/links. Unterminated
  streaming fences and partial links do not panic and remain renderable.
- M4. **Thinking blocks** keep the `●` marker, 2-line preview, and
  `… (N more lines, ctrl+o to expand)` hint; `Ctrl+O` toggles expansion of
  thinking blocks and tool output.
- M5. **Tool cards** (`crates/tui/src/markdown/card.rs`, `agent_turn_projection.rs`)
  are structured transcript items: a running row (`Running a command · $ …` /
  `Using <Tool> · …`), then finished success (`Ran a command` / `Used <Tool>`) or
  error (`Command failed` / `<Tool> failed`) with error styling. Outputs show up
  to 3 non-empty lines when collapsed; longer output shows the last line plus a
  `ctrl+o to expand` hint; expanded shows all non-empty lines wrapped.
- M6. **Live projection** creates tool cards from `tool_call` events and
  matches `tool_result` events by `call_id` (with a name fallback) to update
  status/output in place.
- M7. Plain `Info`, `Notice`, and `Error` transcript lines keep the existing
  indented styles.

## Parity pass (old TUI format)

- P1. Transcript rows use the old one-cell gutter: user ` ❯ `, assistant ` ● `,
  continuation `   ` (gutter + two-space message indent). User text is bold in
  the old `roleUser` colour (added to `Palette` as `role_user`).
- P2. Markdown blocks are separated by exactly one blank line, never trailing;
  h1 is bold+underline, h2 bold, h3+ keep `### ` prefixes; fenced code renders
  ```` ```lang ```` / two-space indented lines / ```` ``` ````; lists keep the
  source marker (`- `, `1. `) with marker-width continuation indent;
  blockquotes use `│ ` + italic dim; rules are `─` up to 80 cols.
- P3. Tables render box-drawn (`┌─┬─┐`, header row, `├─┼─┤` between every row,
  `└─┴─┘`) with column widths scaled to the available width.
- P4. Links show `text (url)` only when the label differs from the URL (mailto
  prefix stripped before comparing); autolinks and bare URLs render once.
- P5. Thinking blocks: ` ● ` marker on the first line, `   ` continuation, 2
  preview lines, `   … (N more lines, ctrl+o to expand)`; live thinking uses
  ` ⠋ thinking…` with `   ` indented italic rows.
- P6. Tool cards use the old header shape: ` ● Running a command · $ cmd` →
  ` ● Ran a command · $ cmd` (success bullet) or ` ✗ Ran a command · $ cmd`
  (error), ` ● Using Read (path)` → ` ● Used Read (path) · N lines`; collapsed
  outcomes are up to 3 dim rows (`… last line` for long Bash output, `first …`
  for other tools); expanded shows `$ command` plus wrapped output under the
  message indent.

## Rewrite pass (2026-12-23): old renderer parity + transcript scrolling

Grounded by a 149-case differential probe of the old `Markdown` component
(`packages/tui/src/components/markdown.ts` + app theme + cli-highlight): our
output matches the old renderer line-for-line and style-for-style on every
case (blank-line adjacency, loose lists, nested tables/quotes/code).

- R1. Block parser (`markdown/parse.rs`, `parse_list.rs`, `parse_syntax.rs`)
  keeps `Block::Space` tokens for blank-line runs; lists are grouped with
  nested `List` blocks, task markers, loose/tight spacing and lazy paragraph
  continuations; blockquotes are block-level (nested quotes, blank `│` lines,
  lazy continuation); tables keep `raw` for the narrow fallback; streaming
  partial closing fences are trimmed.
- R2. Inline parser (`markdown/inline.rs`, `inline_links.rs`,
  `inline_scanners.rs`) produces a nested tree: strong/em/strike/links can
  wrap code and each other (`**bold `code`**`), `*a **b** c*` closes at the
  outer `*`, `snake_case` and `snake__x__y` stay literal, multi-backtick code
  spans, `[text](url)` + bare/angle/email autolinks, images render their alt
  text, `\` escapes.
- R3. Renderer (`markdown/render.rs`, `render_blocks.rs`, `render_list.rs`,
  `render_quote.rs`, `table.rs`, `style_text.rs`): line-for-line old output —
  `• ` bullets / 4-space per-depth nesting, ordered renumbering from the start
  (including `2.` then `10.` siblings), continuation prefix aligned to marker
  width, loose-list blank lines, no auto blank between paragraph and list,
  headings strip all `#` prefixes (h1 bold+underline, h2+ bold), fenced code
  ```` ```lang ```` + two-space indented lines wrapped at width + ```` ``` ````,
  blockquotes dim italic `│ ` with nested blocks, rules `─` × min(width, 80),
  box-drawn tables using the old natural-width / min-word-30 / proportional
  shrink / leftover-distribution algorithm with wrapped cells and a separator
  between every row, raw-markdown fallback when too narrow.
- R4. Code fences are highlighted (`markdown/highlight*.rs`) matching the old
  cli-highlight theme: keywords blue, builtins/types/attrs cyan, numbers and
  comments green, function declaration names yellow, classes blue, strings
  plain, diff `+`/`-` in palette success/error, HTML tags grey, JSON keys
  cyan, YAML keys cyan, unknown languages plain.
- R5. Transcript scrolling (`crates/tui/src/scroll.rs`, `render.rs`,
  `lib.rs`, `app.rs`): follow-end default, PageUp/PageDown page by viewport − 4
  overlap, Home/End top/bottom (only when the transcript can scroll; otherwise
  editor meaning), wheel 1 line per notch (Alt × 5; wheel up = older), a
  centered ` ↓ Jump to bottom ` pill composited on the last transcript row
  while scrolled away, re-attach on submit / new / session resume.
