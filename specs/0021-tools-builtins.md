# Tools parity — builtins (0021e–f)

Continuation of `specs/0021-tools-parity.md` (W0-13/W0-14).

## Requirements

### 0021e — Missing builtins A: plan / notify / permissions / notebook / records / worktree

- R35. `EnterPlanMode` (no parameters, `SideEffect::Session`) returns the old
  entered-plan-mode guidance with the plan file path from
  `facts["plan_file"]` (or the no-path variant), ensures the plan directory,
  errors `Plan mode is already active. Use ExitPlanMode when the plan is
  ready.` when already active, and records metadata. The SDK runtime prepares
  the plan file for every turn and, after a successful `EnterPlanMode`
  tool_result, enables plan mode for subsequent turns with a durable
  `note {plan_mode: true, plan_entered: true}`. Plan mode now blocks
  `TaskStop` and `CronDelete` individually (`Tool '…' is blocked while plan
  mode is active. Call ExitPlanMode first.`) alongside the existing write guard.
- R36. `NotifyUser` accepts `message` (light Markdown), returns
  `message must not be empty.` for blank input, and is gated by the experimental
  flag (`facts["notify_user"]`, `AgentConfig.notify_user`,
  `OMNICODE_NOTIFY_USER`): when off it returns
  `Notifications are disabled; the update was not displayed.` with no event;
  when on it calls `NotifyPort` if present (port failure is an error), returns
  `Update shown to the user.`, attaches `notify_user` metadata and a note that
  the agent turns into a durable `notify_user {message}` event.
- R37. `RequestPermissions` validates a non-empty `rules` array
  (`decision: allow|deny|ask`, `scope: turn-override|session-runtime`,
  non-blank `pattern`, optional `reason`), calls the new object-safe
  `PermissionPort` (`PermissionRuleRequest`/`PermissionGrant` on
  `ToolContext.permission_port`), renders `Granted: …` / `Refused …` lines,
  errors when nothing is granted or the port is missing/fails, reports
  `metadata.granted`, and uses `SideEffect::External` so agent policy asks for
  approval before granting rules.
- R38. `NotebookEdit` supports `read|insert|replace|delete` on `.ipynb` files
  with `path`, optional `index`/`cell_id`, `cell_type` and `source`; validates
  nbformat 4, metadata, cells, cell types and string/array sources, enforcing
  5 MiB notebook / 5 000 cells / 200 k source char caps and a 30 k read summary;
  read prints `nbformat: 4.N`, cell count and per-cell headers
  (`--- cell I [type] id=… ---`), insert/replace/delete return
  `Inserted/Replaced/Deleted cell at index N.`; replace/delete resolve by index
  or cell id; unknown top-level, cell and metadata fields are preserved;
  changing away from `code` drops outputs/execution_count while new code cells
  get `outputs: []`/`execution_count: null`; writes are atomic, refresh the
  read cache, refuse sensitive paths, and report validation/range errors.
- R39. `ArtifactRecord` and `SourceRecord` save durable session records under
  `<session_dir>/artifacts|sources/<kind>-<id>.json` (fallback
  `.omnicode/records`), with `{record, content}` where record carries id, kind,
  name, optional `mediaType`/`note`, `storedChars`, `originalChars`,
  `truncated`, SHA-256 original/stored hashes, `createdAt`, provenance
  `{sessionId, agentId, toolCallId, turnId, origin:"agent-tool"}` and optional
  source `{path, startLine, endLine, totalLines}`. Artifacts truncate at
  `max_chars` (default 256 KiB, max 1 MiB), validate names/notes/media types;
  sources excerpt inclusive line ranges (default 1..=200, 5 MiB file cap,
  `end_line >= start_line`, start-line bounds); both print pretty
  `{path, record}` JSON and attach a `record_saved` note that becomes a durable
  `record_saved {record}` event.
- R40. `WorktreeList`/`WorktreeCreate`/`WorktreeRemove` invoke git with
  argument arrays (no shell), parse `git worktree list --porcelain` into JSON
  `{repository, worktrees:[{path, head?, branch?, bare, detached, locked,
  prunable}]}`, validate branch/base names, require create paths inside the
  repository and non-existent, never pass `--force`, refuse removing the main,
  unregistered or dirty worktrees, and return the old copy strings
  (`Created worktree … on branch …`, `Removed worktree …`). Create/Remove use
  `SideEffect::External` + destructive so agent policy asks for approval.
- R41. Supporting wiring: `limits.rs` pins git worktree timeout/output caps;
  `AgentConfig` gains `session_dir` and `notify_user`, forwarded into
  `ToolContext.facts` (`session_dir`, `notify_user`) by `turn_facts`; the SDK
  runtime sets both (notify from `OMNICODE_NOTIFY_USER`) and the session dir;
  `turn_facts` parses `notify_user`/`record_saved` notes; all nine tools are
  registered in the builtin registry.

### 0021f — Missing builtins B: WebSearch / FetchURL / context budget

- R42. `WebSearch` and `FetchURL` are host-injected tools: object-safe async
  ports `WebSearchPort`/`FetchUrlPort` (with `WebSearchRequest` /
  `WebSearchResponse` / `WebSearchResult` and `FetchUrlRequest` /
  `FetchUrlResponse`) live in `ports.rs` and on `ToolContext`
  (`web_search_port`, `fetch_url_port`, `with_*_port`), and SDK hosts inject
  them through `HarnessOptions::with_web_search`/`with_fetch_url`. The tools
  are only registered by `builtins::register_host_tools` when the host port is
  present; absent host → neither tool appears in the model request/tool list.
- R43. `FetchURL` accepts `url` only, validates fully-formed public http/https
  URLs (rejects other schemes, missing hosts, whitespace/control characters,
  embedded credentials), requires the host port, and renders a top note that
  distinguishes `extracted main text (HTML was converted to plain text)` from
  `full response body verbatim`, followed by `url:`, `status:`,
  `content_type:` and the text plus `[truncated]`; metadata records URL,
  status, extraction/truncation flags and char count. The egress-backed host
  port (`EgressFetchUrlPort`) uses `EgressClient` (policy-checked redirects,
  SSRF/private-network refusal, response size caps), converts HTML with the
  built-in `html_to_text` extractor (drops script/style/comments, turns block
  tags and `<br>` into newlines, strips tags, decodes common entities) and
  clamps extracted text to 50 000 default / 200 000 max characters.
- R44. `WebSearch` accepts `query`, rejects blank queries and a missing host
  port/erroring provider with distinct errors, formats numbered results with
  title, `URL:`, optional `Source:`/`Published:` and indented multi-line
  snippets, prints `(no results)` when empty, and reports provider/result count
  metadata; the tool stays read-only/concurrent-safe with `SideEffect::External`.
- R45. `GetContextRemaining` (no parameters, read-only) reads the
  `context_budget` fact `{window, used, measured, estimated, system, messages,
  tools, measured_input, measured_output}` and prints
  `context_tokens: U (measured M, estimated E)`, `context_window`,
  `remaining_tokens` (or the unknown copy when no window is declared) and a
  breakdown; metadata carries window/used/remaining. `NewContextWindow`
  accepts optional `instruction` (≤2000 chars), returns the scheduled copy
  with the estimated used tokens, attaches a `new_context_window_requested`
  note that the agent turns into a durable event with the instruction, and
  records metadata. Full context-budget accounting and end-of-turn fresh
  segment execution land in W2-11; the current semantics are documented as
  schedule-on-turn-end.
- R46. `AgentConfig` gains `web_search_port`, `fetch_url_port` and
  `context_facts` (forwarded into `ToolContext` ports/facts by `turn_facts`);
  the SDK runtime injects host ports, registers host tools conditionally,
  computes the basic context budget (system + messages + tool specs estimates,
  measured input/output from durable turn usage notes, used = max(measured,
  estimated)) and forwards it; `new_context_window_requested` notes become
  agent events.
- R47. `limits.rs` adds FetchURL default/max character budgets; prompt-surface
  fixtures include the always-registered context tools but never
  WebSearch/FetchURL (no host in the snapshot matrix).

## Out of scope (builtins)

- LSP tool (0021g, W2-21).
- Provider selection/config for WebSearch and end-of-turn fresh-segment
  compaction with full budgets (0029/CLI and W2-11): W0-14 provides host ports,
  the egress-backed FetchURL port, basic budget report and the durable
  fresh-window request event.
- Permission rule persistence/escalation algebra (W2-05/W2-06): RequestPermissions
  delegates to the host PermissionPort and reports granted/refused lines.
