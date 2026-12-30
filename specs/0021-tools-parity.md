# Tools parity (Read/Write/Edit, search, Bash, contract, missing builtins)

Status: implemented 2026-12-26 for 0021a–f (W0-09..W0-14); 0021g LSP implemented 2026-12-30 (W2-21).
0021e–f builtins requirements live in `specs/0021-tools-builtins.md`.
Old/reference (behavior only): `.tmp/plan/archive/06-tools-parity.md`,
`packages/Tools/src/` (read/write/edit) and `packages/engine/src/agent/fileReadCache/`.

## Requirements

### 0021a — Read/Write/Edit + FileReadCache + sensitive

- R1. `Read` accepts `path`, `line_offset` (1-based forward, negative = from the
  end), `column_offset` (0-based, forward reads only), `n_lines` and `max_chars`;
  zero offsets/line counts are rejected with clear errors; output is
  `<line>\t<content>` lines plus a `<system>…</system>` status block reporting
  the read range, total lines, effective budget, completeness, EOF, fragment
  columns, `Next Read` arguments and any encoding/lossy/mixed-ending notes.
- R2. Forward reads start at `line_offset`, honor `n_lines` and stop at EOF;
  a start past EOF returns a complete no-lines page with `End of file reached`;
  negative `line_offset` reads the requested tail window (`-N` = last N lines);
  trailing newlines do not add a phantom line.
- R3. `column_offset` slices the first line's displayed text (excluding the
  line-number prefix), rejects offsets past the line end, is rejected for tail
  reads, and keeps the original column/remaining lengths in the fragment status.
- R4. Preference is complete lines. A single forward line that cannot fit the
  budget is returned as a fragment (`truncated: true`, `Line N fragment:
  columns [a, b) of L. Line continues.`) with `Next Read` carrying the next
  `column_offset`; following `Next Read` arguments reconstructs the line
  exactly without gaps/overlaps. Tail reads return the newest complete lines
  that fit first and point `Next Read` at the omitted earlier range; if no tail
  line fits, the error asks for the forward `Next Read` with arguments.
- R5. `max_chars` defaults to 100 000, is capped at 500 000 including line
  prefixes, separators and the status block (capped requests report the cap),
  and pages never exceed it; budgets too small for text+status return a
  `max_chars=… is too small` error. Read's metadata generic-output limit is
  above 500 000 so the agent loop never double-truncates Read output.
- R6. UTF-8 is read directly (BOM stripped); UTF-16 LE/BE with or without BOM
  is detected and transcoded up to 10 MiB, strict decode first and lossy
  replacement (`U+FFFD`) with a warning counted toward `max_chars`; larger
  UTF-16 files, invalid UTF-8/UTF-16, other encodings and NUL-containing
  binary data are refused with distinct messages; the encoding warning is
  repeated on every page.
- R7. A file that changes while being read (metadata before/after) returns a
  `File changed while reading… Retry Read with the updated file.` error and is
  not recorded as read.
- R8. `Write` accepts `path`, `content` and `mode: overwrite|append` (default
  overwrite), creates parent directories, writes content literally, and append
  adds no newline. New files are exempt from the prior-read rule; existing
  files require a prior Read snapshot in the session and are rejected with
  `FILE_NOT_READ` or `FILE_CHANGED_SINCE_READ` (mtime/size/BLAKE3 hash) when
  absent or stale; successful writes refresh the snapshot.
- R9. `Edit` accepts `path`, `old_string`, `new_string`, `replace_all`; it
  requires a prior Read and rejects stale files (`FILE_NOT_READ` /
  `FILE_CHANGED_SINCE_READ`), empty `old_string`, identical old/new
  (`No changes to make…`), missing matches (`old_string not found…` with
  reload guidance) and ambiguous matches (`old_string is not unique…` with
  `replace_all=true` guidance), unless `replace_all` replaces every match.
  Pure CRLF files match LF input and write CRLF back; UTF-16 files are refused
  for Edit with a convert-to-UTF-8 message; successful edits refresh the
  snapshot so consecutive edits on the updated file work.
- R10. `FileReadCache` (`crates/tools/src/file_cache.rs`) maps canonical path →
  `{mtime_ns, size, hash}`, exposes `record`/`record_snapshot`, `verify`,
  `disarm` (`FILE_READ_EVICTED`) and replay-safe `export`/`import`; it is
  carried in `ToolContext.file_cache`, shared through `AgentConfig.file_cache`
  and the SDK `SessionHandle`, so reads in one turn authorize edits in later
  turns while fresh sessions fail closed.
- R11. `crates/tools/src/sensitive.rs` is the single sensitive-file filter
  (`.env*` with `.env.example/sample/template` exemptions, credential stores,
  `id_rsa|ed25519|dsa|ecdsa` plus variants with `.pub` exemptions,
  `*.pem|key|p12|pfx`, VCS metadata `.git`/`.hg`/`.svn`); `PathPolicy`
  delegates to it. Standalone Read/Write/Edit invocations without a path
  policy fail closed with the shared refusal message; agent runs carry a
  policy, which routes sensitive paths through the approval gate (existing
  approval behavior stays green), and Grep/Glob always filter sensitive files
  (0021b).

### 0021b — Grep/Glob parity

- R12. `Grep` accepts `pattern`, `path` (file or directory, default cwd),
  `type` (ripgrep file type such as `rust`, `ts`, `py`; unknown types are
  rejected), `glob` (relative path/basename glob), `output_mode`
  (`content` default per existing contract, `files_with_matches`,
  `count_matches`), `-i` (plus legacy `ignore_case`), `-n` default true,
  `-A`/`-B`/`-C` (non-negative; `-C` overrides), `multiline`, `offset`,
  `head_limit` (default 250, 0 = unlimited) and `include_ignored`; invalid
  regex, negative counts and unknown types return typed tool errors.
- R13. Content output is `<path>:<line>:<text>` (or `<path>:<text>` with
  `-n=false`), context lines use `-` separators (`<path>-<line>-<text>`),
  groups merge into contiguous ranges with `--` between non-adjacent groups
  only when context is enabled, files are ordered deterministically by path;
  multiline matching enables dot-newline/multi-line flags and marks every line
  touched by a match (so one match spanning lines prints those lines).
- R14. `files_with_matches` returns matched paths ordered by modification time
  newest first (path tie-break); `count_matches` prints
  `Found N [total non-sensitive] occurrence(s) across M file(s).` followed by
  `path:count` lines; pagination applies `offset`/`head_limit` uniformly and
  reports `Results truncated to K lines (total: T[ of a partial result set]).
  Use offset=X to see more.`; no matches returns `(no matches)` (or
  `No non-sensitive matches found` when sensitive files were filtered).
- R15. Ignore handling shares `search_util::walker`: hidden files included,
  `.gitignore`/`.ignore`/`.rgignore` respected when `include_ignored=false`,
  VCS metadata walked-skipped always, `include_ignored=true` disables ignore
  files but still filters sensitive paths and VCS metadata; sensitive files
  are never exposed and are reported as `Filtered N sensitive file(s): paths`
  only when they would have matched (Grep checks match internally without
  emitting content; Glob checks pattern before filtering). Grep skips binary
  (NUL), invalid-UTF-8 and >10 MiB files.
- R16. Grep output is capped at 10 MiB with the
  `[Output truncated at 10485760 bytes …]` warning; search wall-clock budget
  is 20 s producing `Grep timed out after 20s; partial results returned. …` or
  an error when nothing was collected; `search_util` unit tests pin the
  warning copy, timeout budget and output cap helper.
- R17. `Glob` accepts `pattern`, `path` (directory, default cwd), `offset`,
  `head_limit` (default 100, 0 = unlimited) and `include_ignored`; brace
  patterns and `**` work via globset, hidden files are matched, `.gitignore`/
  `.ignore`/`.rgignore` apply, sensitive files and VCS metadata are always
  excluded, and results are ordered by mtime descending then path.
- R18. Glob pagination returns complete paths only: header
  `Showing matches A–B of N.` / `No more matches at offset=…`, footer
  `Continue with the same search arguments and offset=K.` plus
  `To remove the match-count limit, omit offset and use head_limit=0.` when
  limited by count, `Found N matches` when a page exactly fills the limit;
  errors cover missing paths, non-directories and invalid globs; no matches
  returns `(no matches)`.
- R19. Glob enforces a 32 000-character complete-path page budget: when paths
  exceed it, the page keeps only complete leading paths, reports `Character
  limit reached; only complete paths are returned.` and a continuation offset;
  when a managed spill directory is present in `ToolContext.spill_dir`, the
  full selected page of paths is spilled (`ToolResult.spill` with head notice,
  `output_path` in the agent event) and spill failure is an operational error.
- R20. `crates/tools/src/limits.rs` pins Read/Grep/Glob/Bash limits
  (`limits_are_pinned`); `memchr` is used for line splitting; Grep/Glob
  metadata output limits are above their own caps so the agent loop does not
  re-truncate search results.

### 0021c — Bash parity

- R21. `Bash` accepts `command`, `cwd`, `timeout` (milliseconds; foreground
  default 60 000, max 300 000; background default 600 000, max 86 400 000),
  legacy `timeout_ms` alias, `run_in_background`, `description` (required and
  non-blank for background) and `disable_timeout`; zero/negative/over-limit
  timeouts, empty commands, missing background descriptions and non-directory
  `cwd`s return typed tool errors. The description mentions the Windows Git
  Bash runtime; hard-deny tokens, exec-policy `hosts` refusal and sandbox
  preparation (required refusal, auto fallback `[sandbox]` note, bwrap plan)
  are preserved.
- R22. Child processes are spawned through the `TaskPort` seam
  (`ToolContext.task_port` + `with_task_port`, default
  `InlineTaskManager::global()`) with stdin closed (`Stdio::null()`; `cat`
  exits at EOF), the resolved working directory, stdout/stderr pipes and a
  dedicated process group (`process_group(0)` on Unix). The inline manager
  uses standard threads independent of any tokio runtime lifetime.
- R23. Foreground completion reports `exit_code: N` plus `stdout:`/`stderr:`
  sections (and is an error when non-zero); cancellation returns
  `Interrupted by user`. A foreground timeout auto-backgrounds by default
  (`bash_auto_background` fact / `OMNICODE_BASH_AUTO_BACKGROUND=0` disable
  seam; config arrives in W1-05), keeps the same `task_id`, arms the background
  timeout (unless `disable_timeout`) and returns background metadata
  (`task_id`, `pid`, `description`, `status: running`, `automatic_notification`,
  `next_step` lines, `human_shell_hint`) plus `foreground_output`. Explicit
  background runs return the same metadata with `background_started`
  next-steps; background tasks time out to `TaskStatus::TimedOut`.
- R24. Termination sends SIGTERM to the whole process group, waits the grace
  period (default 5 000 ms; configurable on `InlineTaskManager` for tests), then
  sends SIGKILL to the group and waits for reaping. Background timeout, explicit
  stop and cancellation leave no child process alive (process-group test with a
  TERM-ignoring shell + background `sleep`); stopped tasks report
  `TaskStatus::Killed`.
- R25. Live stdout/stderr chunks are delivered as `ToolUpdate { kind, text }`
  with the call id (`ToolUpdateCallback`), wired from
  `AgentConfig.on_tool_output` through `ToolContext.on_update` into task
  reader threads; the SDK runtime emits an ephemeral `tool_output` event
  `{tool_call_id, kind, text}` for tool-card streaming.
- R26. `limits.rs` adds `BASH_BG_DEFAULT_TIMEOUT_MS`, `BASH_BG_MAX_TIMEOUT_MS`
  and `BASH_OUTPUT_CAPTURE_BYTES` alongside the foreground defaults/caps/grace;
  captured output is bounded per stream and clipped cleanly on char boundaries.

### 0021d — Tool contract laws + ports

- R27. `ToolResult` carries up to three values: `content` (canonical
  model-facing stored text), optional `output` (validated ephemeral machine
  value for CodeMode; never stored) and optional `metadata` (compact UI JSON
  bounded independently to 4 KiB by replacing oversized metadata with
  `{truncated: true, original_bytes}`). Serialization round-trips all three and
  omits absent output/metadata.
- R28. Input codec validates arguments before execute (invalid input never
  executes the tool); machine output is validated against
  `ToolMeta.output_schema` and invalid output becomes an error result with no
  machine value; error results always clear `output`; success is one stored
  content + optional output/metadata, failure is error content with at most one
  bounded snapshot.
- R29. Scheduler normalization bounds content head+tail with managed spill
  (`content` limit = tool `max_output_bytes` or 50 000, full text spilled via
  the context spill dir with spill failure as an operational error) before
  hooks and again after each `execute.after` hook.
- R30. `Registry` is a scoped overlay stack: `push_overlay`/`pop_overlay`/
  `with_overlay` shadow same-named tools (latest wins, closing reveals the
  prior layer and its aliases/hooks); registration captures a cloned
  `ToolMeta` (immutable capture) and normalized aliases; `snapshot()` freezes
  the effective registry and the agent turn captures one snapshot per model
  request so calls execute the tools advertised in that request.
- R31. Registration names normalize characters outside `[A-Za-z0-9_]` to `_`
  (whitespace trimmed, existing underscores preserved, empty → `tool`) and the name `execute`
  (case-insensitive) is reserved: registering it is ignored and aliasing it is
  rejected. `resolve` accepts raw/normalized/case variants and aliases.
- R32. `execute.after` hooks (`AfterToolHook` with `ToolCallInfo{call_id,
  name, args}`) are registered per layer in order (base → top), receive the
  canonical bounded result including managed spill paths, may transform it,
  and are re-normalized immediately (hook-produced invalid output is rejected).
- R33. Per-call rejection fails only that call: unknown tools and
  allowlist/hook-removed calls produce individual error `tool_result` events
  while sibling calls in the same batch execute normally; cancellation during
  a tool is a turn cancellation (`TurnOutcome::Cancelled`) and is never
  recorded as a tool result. (Final-step tool calls stay discarded per the
  W0-01 `final_step` contract.)
- R34. `ToolContext` (split into `crates/tools/src/context.rs`) exposes
  optional object-safe ports `memory_port`, `cron_port`, `history_port`,
  `search_port`, `lsp_port`, `media_port`, `notify_port` alongside
  `task_port`, each with `with_*_port` builders; trait defaults fail closed
  with `… port unavailable` errors so hosts implement only what they provide;
  `ToolResult`/`ToolContext` changes compile through all builtins and
  serialization.

### 0021g — `crates/lsp` + `Lsp` tool (W2-21)

Requirements R35–R42 and tests moved to `specs/0021g-lsp.md` (continuation file,
keeps this spec under the 400-line guard).

## Tests

- `crates/tools/src/{sensitive,file_cache,builtins/read_encoding,builtins/read}.rs`
  unit tests: sensitive fixture list, cache record/verify/stale/evict/export-import,
  UTF-8/UTF-16 LE/BE/lossy/refusals, changed-during-read detection (and tail message).
- `crates/tools/tests/read.rs`: forward/tail/negative/empty ranges, columns,
  fragment + Next Read reconstruction loop.
- `crates/tools/tests/read_limits.rs`: tail-budget newest-lines first and
  forward fallback, caps/tiny budget, UTF-16 LE/BE/lossy budget, sensitive and
  missing/directory refusals, generic-limit metadata.
- `crates/tools/tests/write_edit.rs`: write new/parents/append/no-newline,
  prior-read and stale guards, invalid mode, edit guards (empty/same/missing/
  ambiguous/replace_all), consecutive edits, CRLF preserve, UTF-16 refusal,
  sensitive refusal.
- `crates/tools/tests/file_cache_shared.rs`: shared cache across tool contexts,
  isolated fresh context rejection, replay export/import.
- `crates/agent/tests/file_cache_turns.rs`: read in one agent turn authorizes
  an edit in the next turn through the shared `AgentConfig.file_cache`;
  external change between turns rejects with `FILE_CHANGED_SINCE_READ`.
- `crates/lsp/tests/{config,format,stdio}.rs` + `tests/fake_lsp.py`:
  defaults/overrides/root detection/typed unavailable (3), diagnostics/hover/
  locations/symbol formatting and 200-item cap (3), protocol framing/URI unit
  tests (2), and fake-server stdio lifecycle: initialize/config request/
  didOpen/didChange/diagnostics/hover/definition/references/document +
  workspace symbols/pool reuse/shutdown/exit, timeout `$/cancelRequest`,
  missing command, disabled/invalid config, custom server (4).
- `crates/tools/tests/lsp.rs`: Lsp schema/registration/aliases, direct and
  scheduled validation errors, 1-based→0-based conversion and operation
  dispatch through a fake LspPort, path guard/sensitive/unavailable/error
  paths, truncated metadata and cancellation (4).
- `crates/sdk/tests/lsp.rs`: default per-session LSP pool through the Lsp
  tool, fake-server lifecycle/shutdown, and an end-to-end agent turn model
  call invoking `Lsp` with prompt-surface tool listing (2).
- `crates/tools/tests/web_context.rs`: host-tool registration only when ports
  present; WebSearch formatting/queries/errors; FetchURL extracted/verbatim/
  truncation/validation/errors; `crates/tools/src/builtins/fetch_url.rs` unit
  html→text extractor test.
- `crates/tools/tests/context_tools.rs`: GetContextRemaining report/unknown
  window/metadata; NewContextWindow schedule copy/note/metadata/instruction
  limits.
- `crates/sdk/src/web_host.rs` unit test: HTML extraction, max-chars cap and
  strict private-network refusal through `EgressFetchUrlPort`.
- `crates/sdk/tests/host_tools.rs`: absent host → WebSearch/FetchURL omitted
  from request tools while GetContextRemaining reports runtime-computed window;
  injected fake ports → tools listed and executed through them.
- `crates/agent/tests/context_tools.rs`: context facts read by
  GetContextRemaining and `new_context_window_requested` durable event.
- `crates/tools/src/{limits,builtins/search_util,builtins/grep_output}.rs` unit
  tests: pinned limits, memchr line split/cap helper, timeout budget, type
  filter reject, context/separator formatting, count/files/empty copy, timeout
  and output-truncation warning copy.
- `crates/tools/tests/plan_notify_permissions.rs`: EnterPlanMode guidance/
  already-active/no-path/metadata/dir, NotifyUser flag suppression/delivery/
  note/port/error copy, RequestPermissions validation/port/grant/refusal/
  unavailable/failure errors.
- `crates/tools/tests/notebook.rs`: read/insert/replace-by-id/delete with JSON
  preservation, code/markdown field rules, range/schema/action/JSON/nbformat/
  sensitive errors.
- `crates/tools/tests/records.rs`: ArtifactRecord bounded content, hashes,
  provenance, note `record_saved` and validation errors; SourceRecord line
  ranges/defaults/errors and sensitive refusal.
- `crates/tools/tests/worktree.rs`: real temp git repo list/create/remove,
  porcelain JSON, validation (branch/path/outside/existing), dirty/main/
  unregistered refusal, not-a-repo error.
- `crates/agent/tests/builtins_a.rs`: plan mode blocks TaskStop/CronDelete but
  siblings run; notify_user + record_saved durable events and session files;
  WorktreeCreate asks approval in auto mode.
- `crates/sdk/tests/enter_plan.rs`: EnterPlanMode tool call enables plan mode,
  records the note, and blocks workspace writes on the next prompt.
- `crates/tools/src/{registry,execution}.rs` unit tests: key normalization/
  reserved `execute`/aliases; overlay shadow+reveal+snapshot+hooks; output
  validation, error clearing, metadata bounding.
- `crates/tools/tests/contract_laws.rs`: three-value result shape +
  serialization + invalid output/error clearing + metadata/content bounds,
  input validation before execute, overlay stack + snapshot + name
  normalization.
- `crates/tools/tests/hooks_ports.rs`: execute.after canonical bounded
  outcome with managed spill path, re-validation of hook output, scoped hook
  order; port object-safety/injection through ToolContext and a port-reading
  tool.
- `crates/agent/tests/contract_laws.rs`: unknown and hook-removed calls fail
  individually with siblings running; cancellation during a tool yields
  `Cancelled` with no tool_result event.
- `crates/tools/tests/bash.rs`: basic exit/stdout/stderr formatting, stdin EOF
  (`cat`), `cwd` resolution/errors, timeout bounds/empty/description errors,
  foreground timeout auto-background keeping the task id and completing later,
  TERM-ignoring grandchild killed after grace with SIGKILL and no survivor,
  background timeout TimedOut + `disable_timeout` completion, live stdout/stderr
  `ToolUpdate` delivery. `bash_sandbox.rs` and `tools.rs` stay green.
- `crates/tools/tests/{grep,grep_ignore,glob}.rs` (+`grep_common`):
  content/flags/context/glob/type/error matrix; files/count modes and
  pagination; multiline; `.gitignore`/`.ignore`/`.rgignore`/`include_ignored`;
  sensitive filtering with filtered-path notes; Glob braces/mtime/hidden,
  pagination and boundary offsets, complete-path char pages with spill and
  continuation offset, error/no-match copy.

## Out of scope

- Provider selection/config for WebSearch and end-of-turn fresh-segment
  compaction with full budgets (0029/CLI and W2-11): W0-14 provides host ports,
  the egress-backed FetchURL port, basic budget report and the durable
  fresh-window request event.
- Permission rule persistence/escalation algebra and denial weakening checks
  (W2-05/W2-06): RequestPermissions delegates to the host PermissionPort and
  reports granted/refused lines; full policy statements land in 0051.
- Host port implementations/wiring land with their domain crates
  (memory/cron/history/search/media/lsp are landed; notify remains); W0-12
  provides the object-safe seams and injection builders.
- Durable task registry/notifications/TUI task panel and config-driven
  auto-background/tasks limits (W1-05/W1-06) — W0-11 provides the inline seam.
- Document extraction (PDF/Office) and media reads (`ReadMediaFile`, W2-09).
- Evicting read snapshots from compaction projections (cache `disarm` seam is
  ready; wired in the later context-budget wave).
