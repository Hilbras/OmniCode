# Subagents & custom agents

Status: complete — all four work packages implemented 2026-12-26: W1-01 / 0019a (profiles,
builtin agents, agent files, discovery, templates, model pool), W1-02 / 0019b (runner, `Agent`
tool, events, isolation, resume, timeout/cancel, background delivery), W1-03 / 0019c (batch
tasks/schema retry/groups/images, live control, depth/roles, stop-tree, registry/heartbeats,
blocked tools, credential seam, auto-resume), W1-04 / 0019d (CLI `--agent`/`--agent-file`,
TUI `/subagents` page, subagent cards/projection/replay, compaction snapshot entries).
Old/reference (behavior only): `.tmp/plan/archive/04-subagents.md`,
`packages/engine/src/session/agentLifecycle/profile/profiles.ts`,
`docs/en/customization/agents.md`.

## Requirements

### 0019a — `crates/subagent`: profiles, builtin agents, agent files, discovery, templates, pool

- R1. `AgentProfile` carries `name`, `description`, `when_to_use`, `body`
  (system prompt template), `tools: ToolFilter`, `disallowed_tools`,
  `subagents`, `is_builtin`, `source: AgentSource` and `override_builtin`;
  `ToolFilter` is `All | Only(BTreeSet) | None` with `*` glob matching
  (`mcp__server__*`), `is_none`, `allows`, `entries`, `warnings(available)`
  reporting entries matching no available tool, and `tool_allowed` /
  `subagent_allowed` helpers. Agent names validate as kebab-case
  (`[a-z0-9]` segments separated by single `-`, 1–64 chars); empty names
  default from the filename stem.
- R2. Builtin profiles: `coder` (all tools except `Agent`/`AgentSwarm`, cannot
  spawn subagents), `explore` (old read-only exploration tools: NotifyUser,
  Bash, Read, ReadMediaFile, Glob, Grep, SearchSessions, WebSearch, FetchURL,
  memory_search), `plan` (old planning tools: NotifyUser, Read, ReadMediaFile,
  Glob, Grep, WebSearch, FetchURL, memory_search; no shell). All builtins have
  `subagents: None` and `AgentSource::Builtin`.
- R3. Agent Markdown parser: YAML frontmatter between `---` delimiters +
  markdown body; fields `name` (kebab, default filename), `description`
  (required, non-blank), `whenToUse`/`when_to_use`/`when-to-use`, `override`
  bool, `tools`, `disallowedTools`, `subagents`; list or comma-separated
  string; `*` yields All; `[]` yields None; omitted `tools` = All; omitted
  `subagents` = default delegation (coder, explore, plan); unknown frontmatter
  fields ignored; missing/invalid frontmatter, bad names and missing
  descriptions return descriptive errors; `load_explicit_agent` parses strict
  explicit files.
- R4. Discovery precedence explicit > project (`.omnicode/agents` and
  `.agents/agents` from cwd up to the `.git` root, nearest first) > extra
  (`[agents].extra_agent_dirs`, `~` expanded, env
  `OMNICODE_EXTRA_AGENT_DIRS`) > user (`<OMNICODE_HOME>/agents`,
  `<user_home>/.agents/agents`) > plugin dirs > builtin; recursive sorted
  `.md` scan; higher scope wins on name clashes; replacing a builtin requires
  `override: true` (or an explicit file) and otherwise skips with a warning;
  invalid non-explicit files are skipped with warnings; invalid explicit
  files fail discovery; `AgentDiscovery` exposes profiles map, get/list/names.
- R5. Template renderer uses the same `${name}` placeholder engine as prompt
  templates: caller `Vars` plus `${base_prompt}` injected from the default
  prompt; unknown placeholders stay verbatim; bare `$` and unclosed `${` stay
  literal; no shell/JS evaluation.
- R6. Config sections: `[agents] extra_agent_dirs` (unknown fields rejected,
  `resolved_dirs(home)` expands `~` and honors `OMNICODE_EXTRA_AGENT_DIRS`
  colon/semicolon list) and `[secondary_model] default_model + models` where
  each entry is `{provider, model, optional effort}`; both merge through
  global/project and managed layers; unknown fields rejected.
- R7. `ModelPool::from_config` / `resolve(requested, primary)` resolves
  `Some("primary")` and empty to the caller binding, named aliases to the
  configured provider/model/effort (effort inherits primary when absent), the
  configured default alias when no model is requested, and inheritance when no
  default is set; unknown aliases and incomplete entries return errors;
  `ModelBinding::alias()` yields `provider/model`.
- R8. New workspace crate `crates/subagent` registered in the root workspace
  and exported from `crates/subagent/src/lib.rs` (modules profile, builtins,
  agent_file, discovery, template, pool); `omnicode-subagent` wired in the
  workspace dependencies for sdk consumption in W1-02.

### 0019b — subagent runner, `Agent` tool, events and session isolation

- R9. Every spawn allocates a session-monotonic `AgentId` `agent-<n>` (scanning existing
  `agent_spawned` records once, then incrementing under a lock); the child has its own wire
  log `sessions/<sid>/agents/<agent>/wire.jsonl` (via `SessionStore::append_agent_event`),
  and the parent log contains only the parent's `Agent` tool call/result plus
  `agent_spawned` / `agent_completed` / `agent_failed`; child prompts/assistant/tool events
  never enter the parent log, and child prompts never rewrite session `last_prompt`/title
  metadata (`append_agent_event` skips main metadata side effects; synthetic parent prompts
  with `synthetic: true` are ignored by metadata updates).
- R10. Child context isolation: a new child starts with only its prompt as history and the
  rendered profile body as its system frame (same `${var}` template engine as the prompt,
  `${base_prompt}` embeds the parent prompt; blank body falls back to a role line). `resume`
  rebuilds the child's prior conversation from its own wire records (`prompt_submitted`,
  `assistant_message` text/thinking/tool calls, `tool_result` grouped tool rows) and appends
  the next prompt to that context.
- R11. Tool allowlist enforced before execution: the child registry is filtered by
  `profile.tool_allowed` (tools + disallowed globs; builtin profiles cannot see or call
  `Agent`/`AgentSwarm` because `can_spawn_subagents()` is false); all known filtered-out
  names are passed as `AgentConfig.denied_tools`, and a call to one is refused with
  `tool '<name>' is not allowed for this agent` before lookup/execution (visible tool specs
  exclude them).
- R12. Permission inheritance: child config inherits the parent's `permission_mode`,
  `hard_deny`, `shell_policy` (dangerous guard/exec policy/sandbox), `file_cache`, `home`,
  `session_approved` fingerprints and path policy chain. A parent-approved action
  fingerprint runs without re-asking the child approval hook; other risky calls reach the
  host child-model approval hook (fail-closed deny by default) and follow policy.
- R13. Model pool binds at spawn: new spawns resolve `model` via `ModelPool` (`primary`,
  named alias, pool default or caller inherit; provider/model/effort recorded in
  `agent_spawned.model` and used as child config). `resume` recovers profile type and model
  binding from the parent's `agent_spawned` record, keeps the original model even if the
  current pool/primary differs, and rejects combining `resume` with `subagent_type` or
  `model`; unknown resumes/types fail with errors.
- R14. Timeout and cancellation: `[subagent] timeout_ms` config + `OMNICODE_SUBAGENT_TIMEOUT_MS`
  override (`0` disables; default 2 h; `resolve_timeout_ms(print_mode)` yields none in print
  mode when unset). A timeout or parent cancel fires the child `CancelToken`, stops child
  background tasks, emits `agent_failed`, and returns a typed error (`subagent timeout after
  <ms> ms` / `subagent cancelled`); parent cancellation never corrupts the parent turn.
- R15. Completion waits for the child's own background tasks: each child receives a fresh
  per-child `InlineTaskManager` through `AgentConfig.task_port` → `ToolContext.task_port`;
  after its turn settles the runner drains all still-running child tasks (bounded by the
  child timeout) before emitting `agent_completed`/returning the handoff.
- R16. Foreground `Agent` calls return the child's final assistant text as the tool result;
  `run_in_background` returns immediately with `status: "background"` and, on completion or
  failure, invokes the host delivery callback with `[agent-<id>] <result>` (or
  `[agent-<id>] failed: <error>`). The SDK delivery callback records a durable synthetic
  parent `prompt_submitted` (`synthetic: true, source: "subagent"`) that
  `history_from_events` turns into a user message without changing title/last_prompt.
- R17. Protocol events: `EventKind::AgentSpawned` (`agent_id`, `subagent_type`, `description`,
  `parent_agent`, `model{provider,model,effort}`, `resumed`, `background`), `AgentCompleted`
  (id/type/description/parent/`result_preview` ≤2000 chars/`result_chars`/`usage`) and
  `AgentFailed` (id/type/description/parent/`error`); spawned is recorded before the child runs,
  completed only on success, failed on model error/timeout/cancel/task drain failure.
- R17a. TUI background-agent lifecycle: background spawns render old
  `BackgroundAgentStatusComponent` cards (`<name> agent started/completed/failed in background`
  / `stopped`, dim `(model · effort · description · error)` detail) and update in order on
  completion/failure; foreground spawns use the single/group Agent cards. Child `notify_user`
  events forward as ephemeral `child_event` into the Updates panel. `/tasks` opens an
  `Agent activity` viewer for agent tasks with activity, tool rows/live outputs, result/error,
  `↑↓`/PgUp/PgDn/g/G scroll, `Ctrl+O` expand, `Q/Esc` close.
- R18. Builtin `Agent` tool: parameters `prompt` (required non-blank), `description`
  (required, 3–5 whitespace words), `subagent_type` (optional, default `coder`),
  `resume`, `run_in_background`, `model`; validates description and rejects `resume` combined
  with type/model before calling the port; fails closed without a host port; returns handoff
  text or a background-started notice plus structured output/metadata
  (`agent_id,subagent_type,status,resumed,...`); durable `tool_result` includes optional
  `metadata` and `structured_output` when the tool supplies them.
- R19. Host seams: `tools::ports::{SubagentPort, SubagentRequest, SubagentOutcome}`,
  `ToolContext.subagent_port`, `AgentConfig.{subagent_port, denied_tools, task_port}`
  (wired through `turn_facts`), subagent crate modules `{model,history,events,runner,
  runner_exec}` with scriptable `ChildModel` trait (`call`, `approve`, `on_event`) and
  `SubagentRunner` implementing `SubagentPort`; SDK `subagent_runtime` discovers profiles,
  builds the runner + production `ProviderChildModel` (egress provider hooks + approval
  handler) and injects it into every parent turn.

### 0019c — batch delegation, live control, depth/roles, stop-tree and pool seams

- R20. Batch `tasks[]`: each entry has required non-blank `goal`, optional `context`,
  `output_schema`, `images`, `group`. Tasks run in parallel (bounded by task count ≤
  `max_concurrent_children`, default 10, overridable via `subagent_max_concurrent_children`
  fact) and return ordered results (`task_index`, `agent_id`, `subagent_type`, `description`,
  `provider`, `model`, `status`, `group`, `goal`, `result`, `raw_summary`, `schema_valid`,
  `schema_errors`, `retries`, optional `error`) plus `groups` buckets keyed by group name
  (default `default`), so tasks sharing a group are returned together. Child descriptions are
  derived from the goal into 3–5 words; prompts include `Context:` and `Attached images:`
  sections.
- R21. `output_schema`: object or JSON-object string; validated by a built-in recursive schema
  checker (type/required/properties/additionalProperties/enum/items/min-max items/length/
  min-max, paths `$...`). The child prompt appends an explicit `OUTPUT CONTRACT` block; the
  parent extracts JSON from fences/prose, validates the final answer, and on failure performs
  exactly ONE bounded correction retry by resuming the same child with the validator errors
  and contract. Results keep the original answer as `raw_summary`, corrected answer as
  `result`, `schema_valid`, `schema_errors` (≤10), and `retries` (0|1); a failed retry records
  `schema_valid=false` with errors; schema-less tasks take no new path.
- R22. `images` (per task or top-level fallback, ≤8 per task): entries must be local paths or
  http(s)/`data:image/` URLs; non-allowed schemes and empty entries error before any spawn;
  more than 8 errors with the per-task limit copy. Any images require vision enabled
  (`subagent_vision` fact or `OMNICODE_SUBAGENT_VISION` truthy); otherwise fail closed with
  a vision-gating error before spawn.
- R23. Live control via `Agent` `action`: `spawn` (default) | `list` | `steer` | `stop` |
  `continue`. `list` returns ids/status/type/role/depth/description/tool count/progress/
  transcript path; `steer(subagent_id,message)` queues text into the running child's
  `SteerInbox` (delivered at its next step/tool-result boundary) and errors for unknown,
  non-running, blank-message or closed children; `stop(subagent_id)` cancels the child and
  descendants, waits for settlement, and returns `SubagentStopResult { info, result, stopped }`
  with partial final text; `continue(subagent_id,message)` resumes a finished child as a
  normal spawn (default foreground, optional background override), preserving its context and
  model; unknown actions error listing valid values. Control actions require only their
  arguments (tool schema requires none; per-action validation runs in execute).
- R24. Roles are depth-derived: new child depth = parent depth + 1; `role_for_depth(depth,
  max_spawn_depth, orchestrator_enabled)` returns `orchestrator` iff the kill switch is on and
  `child_depth < max_spawn_depth`, else `leaf` (defaults: max_spawn_depth 1,
  orchestrator_enabled true, max_concurrent_children 10; config `[subagent]` keys and env
  overrides `OMNICODE_SUBAGENT_MAX_CONCURRENT_CHILDREN/_MAX_SPAWN_DEPTH/_ORCHESTRATOR_ENABLED/
  _AUTO_RESUME`). A runner at `depth >= max_spawn_depth` rejects spawns with `delegation depth
  limit reached (depth=..., max_spawn_depth=...)`; active running children ≥ limit rejects with
  `max_concurrent_children limit reached (...)`; orchestrator children get a nested runner
  sharing the session registry with `parent_agent=child`, inherited limits/policy/model, and
  delegation permitted despite leaf-oriented profile filters (leaf children cannot see/call
  `Agent`); orchestrator type allowlist is the profile's `subagents` filter or the default
  `coder/explore/plan` delegation filter when unset.
- R25. Blocked tools: children inherit the parent's tool registry filtered by profile minus
  `DELEGATE_BLOCKED_TOOLS` (`AgentSwarm`, `AskUserQuestion`, `CronCreate/Delete/List`) and,
  for leaf children, minus `Agent`; blocked names are hidden from visible tool specs and
  pre-execution refused with `tool '<name>' is not allowed for this agent`.
- R26. Background-by-default top-level: the SDK sets main-agent fact
  `subagent_background_by_default=true` (and child/orchestrator fact false), so model-facing
  top-level spawns default to background unless `run_in_background: false` is passed; children
  (orchestrator workers) default foreground. Explicit booleans always win. Batch spawns
  respect the same default.
- R27. Session registry (`AgentRegistry` shared by runner clones, preloaded from durable
  parent events when empty) tracks every child: `agent_id`, type, description, parent,
  depth, role, status (running/completed/failed/stopped), provider/model, goal, result,
  error, children, tool_count, progress, heartbeat_ms, started_ms, transcript_path, cancel
  token and steer inbox. Child prompt append reserves the transcript before returning;
  hooks/model/approvals update heartbeat, progress and tool count; completion/failure/stop
  update status and notify waiters after durable events. `stop` computes the descendant
  tree, marks `stop_requested`, cancels every running descendant (stop-tree), waits for all
  to settle (30 s bound), and stopped children settle as `stopped` with their last assistant
  text as partial result and `agent_completed { stopped: true }` in the parent log; sibling
  runner threads still deliver at most one completion/failure.
- R28. Per-child credential seam: `ChildCredential { provider?, base_url?, api_key? }` and
  `CredentialPool::lease(agent_id, binding) -> Result<Option<ChildCredential>, String>` are
  called during spawn preparation; the lease is exposed on `ChildModelContext.credential`;
  pool errors abort spawn before any events; `Ok(None)` inherits parent credentials.
- R29. Auto-resume: `[subagent] auto_resume` (default false, env override) makes foreground
  spawns automatically resume a failed child up to 2 times with the continuation prompt
  `Continue the task after the previous failure.`, reusing the child's id/context/model and
  emitting the usual failed/spawned-resumed/completed events; stopped/timeout/cancelled
  children are never auto-resumed; background spawns keep existing failed-event behavior.
- R30. Tool/agent seams: `SubagentPort` gains `list`, `steer`, `stop`; `SubagentRequest`
  carries optional `images`; `SubagentOutcome` carries `role` and `depth`; new
  `SubagentInfo`/`SubagentStopResult`; `AgentConfig.extra_facts` merges into `ToolContext`
  facts (subagent background default, max concurrent children, vision, depth/role for
  children); `Agent` tool schema documents action/tasks/images/group/output_schema/
  subagent_id/message with no required keys (per-action validation); durable `tool_result`
  includes `metadata`/`structured_output`; SDK subagent runtime configures registry/limits/
  roles/auto-resume and injects extra facts each turn.

### 0019d — CLI/TUI surfaces, subagent cards and compaction snapshot

- R31. CLI `--agent <name>` and `--agent-file <path>` (global flags) start a new main-agent
  session with a bound profile. Validation is fatal before any session work: combining
  `--agent` with `--agent-file` errors `Cannot combine --agent with --agent-file.`;
  combining either with `--session`/`--resume`/`--continue` errors `Cannot combine
  --agent/--agent-file with --session/--continue: the agent is bound at session creation and
  the bound agent is restored automatically on resume.`; `--agent` must be kebab-case;
  `--agent-file` parses strictly (relative paths resolved against cwd) with `Invalid agent
  file "<path>": ...` on error and binds the profile name defined by the file while keeping
  its path. Binding is durable via `SessionHandle::bind_agent_profile` (`agent_profile_bound`
  event) and restored by `main_agent_profile` on re-opened sessions.
- R32. Runtime honors a bound main-agent profile: discovery includes config extra dirs and
  the bound explicit file; missing profiles fail with a durable `note` error (phase `agent`);
  the main system prompt renders the profile body with `${product_name}`, `${product_slug}`,
  `${model}`, `${cwd}` and `${base_prompt}` embedding the default prompt (blank body keeps the
  base); the main tool registry is filtered by the profile's `tool_allowed` allowlist both
  before budgeting and again after MCP attach. TUI startup passes `(name, file)` through
  `run_with_agent_profile` → `AppState.agent_profile/agent_file` and binds newly created
  sessions; headless `prompt` new sessions bind the selection before the first turn.
- R33. TUI `/subagents` command opens a read-only full-screen takeover page listing every
  discovered profile (builtin, plugin, user, extra, project) with its scope label, description
  and optional `whenToUse`; ↑↓/j/k navigate, Esc/q closes, Enter does nothing; slash command
  registry includes `subagents` ("Browse available subagent profiles").
- R34. Subagent cards (old Agent card parity): durable `agent_spawned` inserts a
  `TranscriptKind::Subagent` card (`agent_id`, type, description, role, depth, status, summary,
  model/effort, timestamps, tokens) or refreshes/reset an existing one for resumed runs;
  `agent_completed` updates it (completed, or stopped when `stopped: true`, summary =
  `result_preview`, tokens from usage); `agent_failed` updates it (failed, summary = error);
  late/background completions update in place rather than duplicating; unknown ids create
  fallback cards. Live projection and session replay (`sessions_replay`) share the durable
  rules. Ephemeral child events (`assistant_delta` text/thinking, `tool_call`, `tool_result`)
  update the matching card live (streaming tone/tail, sub-tool activities/key arg/status/output);
  replay does not include ephemeral child events. Rendering follows old `ToolCallComponent`/
  `AgentGroupComponent`: a single card shows marker + `<Type> Agent` + status + 60-char
  description + `· model · effort · N tools · elapsed · tokens`, a `Using/Used <tool> (<arg>)`
  summary line and a fixed two-row `│` window (active tail text/thinking, completed assistant
  text or summary, failed error); 2+ consecutive Agent cards render as a branch tree (`●
  Running N agents (breakdown) · elapsed` or `● N <type> agents finished`, `├─`/`└─` rows with
  phase tails, second-line activity/`Error:`; still-working fallback). The generic `Agent`
  tool card is suppressed live and replay (pre-spawn validation errors render `Agent: <error>`).
  Card rendering runs inside the one-cell transcript gutter (child width `width - 2`).
- R35. Compaction snapshot uses real session subagent entries:
  `subagent_snapshot_from_events` folds `agent_spawned/completed/failed` into
  `SubagentSnapshotEntry { task_id, agent_id, description, subagent_type, status, summary }`
  (running → completed/stopped/failed, summary from result preview or error);
  `render_subagent_snapshot` includes the bounded summary; `build_recovery_sections` accepts
  subagent entries and appends the snapshot only when non-empty; manual compaction
  (`compact_session`) and auto-compaction (`maybe_auto_compact`) pass entries derived from
  the session's events. Footer caps/forged-heading protection stay intact.

## Tests

- `crates/config/src/{agents,secondary_model}.rs` unit tests and
  `crates/config/tests/config.rs` parse/merge/unknown-field matrix.
- `crates/subagent/src/profile.rs`: filter tokens/globs/warnings and kebab-name
  validation.
- `crates/subagent/src/builtins.rs`: coder/explore/plan tool sets and no spawn.
- `crates/subagent/src/agent_file.rs`: frontmatter defaults/lists/aliases/
  override/unknown-field tolerance and validation error matrix.
- `crates/subagent/src/discovery.rs`: precedence explicit > project > extra >
  user > plugin > builtin, recursive scan, builtin override rule, invalid
  skipped with warning, explicit invalid fatal.
- `crates/subagent/src/template.rs`: vars, base_prompt embedding, unknown
  preserved, bare `$` safe.
- `crates/subagent/src/pool.rs`: default/primary/named/inherit/effort/errors.
- `crates/subagent/tests/{runner,runner_control}.rs` + `common/mod.rs`: isolation/own wire
  log/events, allowlist visibility + pre-execution refusal, approval inheritance + new risky
  approval, background delivery, resume/context/model binding, timeout cancellation, parent
  cancel propagation, completion waiting for child background tasks, failure events;
  history reconstruction unit tests in `src/history.rs`.
- `crates/tools/tests/agent_tool.rs`: schema/metadata, argument validation matrix, fail-closed
  port absence, foreground/background/resume forwarding and structured outcomes.
- `crates/sdk/tests/subagents.rs`: local SSE end-to-end parent → `Agent` → isolated child
  → handoff + events, durable synthetic background result without metadata pollution.
- `crates/config/src/subagent.rs` + `tests/config.rs`: timeout default/0/print, limits/
  orchestrator/auto-resume resolvers, merge, unknown-field reject.
- `crates/subagent/tests/{runner_delegation,runner_control_extra}.rs`: concurrency cap and
  depth limit, nested orchestrator depth/role/tool inheritance + kill switch, blocked tools
  visible+refused, steer at next step + progress/heartbeat/transcript, stop partial result,
  stop-tree stopping descendants.
- `crates/subagent/tests/runner_control.rs`: auto-resume retry/events and credential pool
  lease/error seam (plus W1-02 tests).
- `crates/tools/tests/{agent_batch,agent_control_tool}.rs` + `agent_common/mod.rs`: batch
  schema validation + bounded retry + raw summary + group buckets, images/vision/limits,
  list/steer/stop/continue control actions, top-level background default + explicit override.
- `crates/tools/src/builtins/agent_schema.rs` unit tests: recursive schema validation,
  fence/prose extraction, contract/retry messages.
- `crates/subagent/src/depth.rs` unit test: roles by depth, kill switch, blocked tool matrix.
- `apps/cli/tests/agent_flags.rs` + `apps/cli/src/agent_select.rs` unit tests: flag conflicts
  (`--agent`/`--agent-file`/`--session`/`--continue`), invalid names, invalid/missing files,
  valid file parsing and version pass-through.
- `crates/tui/tests/{subagents_page,subagent_cards}.rs`: `/subagents` render with project +
  builtin scopes and read-only keys; subagent card grouping, status/summary updates on
  completion/stop/failure, background completion in place, and replay projection.
- `crates/sdk/tests/subagent_compaction.rs`: snapshot entries from durable events (running →
  completed/stopped/failed with summaries) rendered into the footer section.
- `crates/sdk/tests/subagents.rs`: bound main-agent profile filters request tools, renders
  profile system prompt with vars, and restores the binding on session reopen.

## Out of scope

- Plugin agent contributions beyond scanning supplied plugin directories (full
  plugin loading lands in W1-13).
