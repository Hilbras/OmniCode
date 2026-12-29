# Session history — budgets, context tools and usage accounting (0023e)

Continuation of `specs/0023-history.md` (W2-11).

## Requirements

### 0023e — Budgets, context tools, usage accounting

- R31. `[budgets]` config (`crates/config/src/budgets.rs`): `[budgets.session]`
  and `[budgets.agent]` each accept optional `max_tokens`, `max_turns` and
  `max_wall_clock_seconds` (absent or `0` = unlimited; wall-clock resolves to
  milliseconds). Optional `[budgets.pricing]` accepts `input_per_mtok`,
  `output_per_mtok`, `cache_read_per_mtok` and `cache_write_per_mtok` (USD per
  million tokens, `0` = unpriced class). Defaults resolve to no limits and no
  pricing; unknown fields are rejected; layered merge is field-wise for
  limits/pricing between global and project, while managed replaces the whole
  section. Exported types: `BudgetsSection`, `BudgetLimitsSection`,
  `BudgetPricingSection`, `BudgetLimits`, `ModelPricing`,
  `ResolvedBudgetsConfig`; `ModelPricing::cost_usd` computes per-token-class
  cost.
- R32. Usage accounting (`crates/sdk/src/usage.rs`): `UsageTotals
  {input_tokens, output_tokens, cache_read_tokens, cache_write_tokens,
  requests, turns}` with `prompt_tokens()`, `total_tokens()` (all prompt
  classes + output), `add_usage()`, `cost_usd(pricing)`.
  `usage_totals(events)` aggregates `assistant_message` usage and
  `agent_completed` subagent usage (cached tokens included) and counts
  `prompt_submitted` turns; `usage_for_agent(events, agent_id)` attributes the
  main agent's prompts/messages or a subagent's `agent_completed` runs;
  `turn_usage(events, turn)` returns one 1-based prompt turn's usage;
  `usage_report(events, pricing)` returns `UsageReport {session, agents,
  current_turn, by_turn, cost_usd?}`. `SessionHandle::usage_report()` reads
  `[budgets.pricing]` from config; `SessionHandle::usage_totals()` and
  `turn_usage(turn)` expose the aggregates directly.
- R33. Budget evaluation (`crates/sdk/src/usage_budget.rs`):
  `check_budget(scope, limits, totals, started_at_ms, now_ms)` returns the
  first `BudgetBreach {scope, limit, used, limit_value}` in tokens → turns →
  wall-clock order, using `>=` boundaries; absent/zero limits never trigger.
  `turn_budget(budgets, events_before, now_ms)` builds the per-turn
  `omnicode_agent::TurnBudget` from the tightest remaining session or agent
  token/wall-clock limit (carrying `BudgetLimit {scope, limit_value, base}`
  per dimension). `budget_facts(budgets, events, now_ms)` renders
  used/limit/remaining JSON for `GetContextRemaining`; `budget_lines(...)`
  renders `/usage` status lines.
- R34. Enforcement (`crates/sdk/src/runtime_turn.rs`, `crates/agent/src/turn.rs`,
  `crates/subagent`): at prompt start the SDK checks session and main-agent
  limits against events recorded before the new `prompt_submitted`; a breach
  appends a durable `budget_reached` event (`{scope, limit, used,
  limit_value}`) and returns the turn without calling the model. Remaining
  bounds are passed as `AgentConfig.budget`; `run_turn` stops mid-turn before
  further work when accumulated turn tokens (`base + usage.context_tokens()`)
  or elapsed wall clock (`base + turn elapsed`) reach the limit, emitting
  `budget_reached` and ending with `TurnOutcome::BudgetReached`
  (`"budget_reached"`), while the assistant response that crossed the limit is
  recorded first. Subagent runs inherit the bound through
  `SubagentSettings.turn_budget` and report budget stops as failures with a
  `budget_reached` reason. Protocol adds `EventKind::BudgetReached`
  (`"budget_reached"`).
- R35. `GetContextRemaining` (`crates/tools/src/builtins/context.rs`): keeps
  the `context_tokens` / `context_window` / `remaining_tokens` / `breakdown`
  report (system, messages, tools, measured input/output) and appends
  `{scope}_budget_{tokens,turns,wall_clock_ms}: used U / L (remaining R)` lines
  from `facts["budget"]` plus a estimates note; metadata carries `budget`.
  Context facts are computed from the current events and `[budgets]` in
  `runtime_turn`.
- R36. `NewContextWindow` fresh segment (`crates/sdk/src/context.rs` +
  `runtime_turn`): when a turn produced a `new_context_window_requested` event
  (from the tool's note, with optional `instruction`), the SDK runs a full
  compaction at turn end with `source: "new_context_window"` and that
  instruction through the existing compaction pipeline (summary + live state
  reminder/todos/recovery footer), includes the newly appended
  `compaction_started`/`compaction_applied` (`source`, `instruction`,
  `summary`)/`compaction_completed` events in the turn, and the next request
  rebuilds from the compaction summary (fresh context segment). A compaction
  failure is recorded as `note {kind: "new_context_window_failed", error}` and
  never fails the turn.
- R37. `/usage` (`crates/tui/src/usage_panel.rs`, `extra_cmds.rs`): when
  `[budgets]` limits/pricing are configured, appends a `Budgets` section with
  session/agent token, turn and wall-clock used/limit/remaining lines and an
  `estimated cost: $…` line from pricing.
- R38. Tests: `crates/config/tests/budgets.rs` (4: parse/resolve, defaults and
  zero-disabled, unknown-field rejection, global/project/managed merge);
  `crates/sdk/tests/usage_accounting.rs` (5: session/turn/agent totals with
  cached tokens + pricing + report, budget stop matrix incl. exact boundaries
  and ordering, tightest-scope `turn_budget`, `budget_facts`/`budget_lines`
  math, config round-trip); `crates/sdk/tests/usage_budgets.rs` (4: session
  turn-limit stop, session token-limit stop, mid-turn agent token stop with
  recorded response + `turn_outcome: "budget_reached"`, `NewContextWindow`
  end-to-end with scripted mock responses → end-of-turn compaction with
  `source: "new_context_window"`, instruction forwarding, fresh summary
  history and second-request summary context); `crates/agent/tests/budget.rs`
  (3: token stop before tool calls, below-limit completion, wall-clock stop
  before first model call); `crates/tools/tests/context_tools.rs` (budget
  lines/metadata). Existing workspace tests remain green.
