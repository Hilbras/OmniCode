# TUI AskUserQuestion dialog

Status: implemented 2026-12-23 (`crates/tools/src/question.rs`,
`crates/tools/src/builtins/ask.rs`, `crates/agent/src/{lib,turn}.rs`,
`crates/sdk/src/{approvals,runtime,session}.rs`, `crates/tui/src/pages/question*.rs`,
`crates/tui/src/{app,agent_turn_live,render}.rs`, `crates/tui/src/markdown/card.rs`).

Root cause fixed: `AskUserQuestion` was a placeholder that immediately returned
`{"status":"awaiting_user"}` without blocking or showing UI; the TUI rendered the raw JSON.

## Tool contract (`crates/tools`)

- Q1. `AskUserQuestion` schema matches the old tool: `questions` array (1-4), each item
  `{question, header?, body?, options?: [{label, description?}], multi_select?, other_label?,
  other_description?}` plus optional `background`. Options may be empty (Other only).
- Q2. Validation (`question::parse_request`): non-empty questions, max 4 questions, max 4
  options, unique question texts, unique option labels within a question; old error wording.
- Q3. Execution: blocks on `ToolContext::ask_user` (`QuestionHook`); returns
  `{"answers": {<question>: <answer>}}`, or `{"answers": {}, "note": "User dismissed the
  question without answering."}` on dismissal. No host callback → error with the old
  `Question unsupported` message. `background: true` → typed error (background tasks not
  available).
- Q4. `ToolContext::ask_user` is `Option<QuestionHook>` (cloneable, `Debug`-safe wrapper over
  `QuestionCallback`).

## Agent + SDK

- A1. `AgentConfig.ask_user: Option<QuestionHook>` is passed into `ToolContext` by the turn
  loop. `AskUserQuestion` is allowed in all permission modes (no deny); read-only, side
  effect `None`.
- S1. SDK question types re-export `omnicode_tools::question::{QuestionRequest, QuestionItem,
  QuestionOption, QuestionAnswer}`; `QuestionHandler = QuestionCallback`.
- S2. `SessionHandle::set_question_handler` is wired into `run_prompt` via
  `runtime::PromptInteractions { approval, question }` → `AgentConfig.ask_user`.

## TUI dialog (`crates/tui/src/pages/question*.rs`)

- T1. When the worker calls the question handler, it sends `TurnMsg::QuestionRequest(req)` and
  blocks up to 600 s on a decision channel; `App.pending_question` holds `PendingQuestion`
  (`QuestionPage` + answer sender). Cancel/finish dismisses the pending dialog.
- T2. Layout matches old `QuestionDialogComponent`: top rule, ` question`, tab strip
  (`(○) Label` / `(✓) Label` / active highlighted ` Label `, trailing ` Submit `), `? ` wrapped
  question, optional body (max 12 lines), options with `  → [n] ` cursor / `    [n] ` /
  multi-select `  [✓] `, descriptions indented 8, `showing a-b of n` when scrolled (6 visible),
  hint line (`↑↓ select  1-N / ↵ choose|toggle  ←/→/tab switch  esc cancel`; other-edit:
  `type answer  ↵ save  tab switch  esc cancel`), bottom rule.
- T3. Keys: `↑↓` move, `1-9` choose/toggle, `Enter` choose/toggle (single-select advances to the
  next unanswered question or Submit tab; single-question dialog auto-submits), `Space` toggles
  multi-select, `←/→/Tab` switch tabs (wraps; Submit tab: `↑↓` + `1/2` + `Enter` for
  Submit/Cancel), `Esc`/`Ctrl+C`/`Ctrl+D` dismiss, `Ctrl+O` toggles tool-output expansion without
  closing the dialog.
- T4. Implicit `Other` option (label/description overridable) opens an inline input; `Enter`
  commits non-empty text; left/right/home/end/backspace/delete edit; drafts survive tab moves.
- T5. Review/Submit tab: `Review your answer before submit`, warning `Some questions are still
  unanswered.`, each question as `  Q  <question>` and `  →  <answer>` or `  →  Not answered`,
  `Ready to submit your answers?`, actions `  → [1] Submit` / `    [2] Cancel`, hint
  `↑↓ select  1/2 choose  ↵ confirm  ←/→/tab switch  esc cancel`.
- T6. Answers map back to question texts; empty map → Dismissed.

## Transcript card

- C1. `AskUserQuestion` tool card uses the old labels: `● Waiting for your input` (running),
  `● Collected your answers` (ok), `✗ Could not collect your input` (error); background variants
  `Starting/Started background question`. Successful results render as `Q  <question>` (dim) +
  `→  <answer>` (primary mark, text) lines instead of raw JSON; dismissal shows the dim note;
  errors show the error text in red.
- C2. The synthetic `→ Tool` info row after assistant tool_calls was removed (old TUI only
  renders tool cards).

## Tests

- `crates/tools/tests/question.rs` (3): parsing/validation, host answers, dismissal/unsupported/
  background.
- `crates/tui/tests/question.rs` (7): layout + auto-submit, multi-question review flow,
  Other/dismiss, multi-select space, tool-card labels/Q&A, answer mapping, tabs/unanswered.
- `crates/tui/tests/question_live.rs` (1): mock SSE turn → dialog appears → Enter answers →
  `Collected your answers` + Q/A + follow-up answer.
- PTY verified: option dialog, auto-submit, answer card; empty-options (`Other` only) dialog,
  inline Other input, commit and card.
