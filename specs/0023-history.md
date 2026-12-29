# 0023 — Session history: file snapshots, search, media, export and budgets

Status: **0023a implemented 2026-12-29** — new `crates/history` (content-addressed
file snapshots, bounded diffs, restore, retention, store lock/orphan identity
guard, optional git checkpoints), SDK per-turn recording + `HistoryPort` +
history-backed `RestoreFile`, `file_restore` flag, `/restore` and `/add-dir`
TUI commands, workspace additional directories, and optional history export.
**0023b implemented 2026-12-29** — FTS search projection migration and rebuild,
filtered session/global queries with snippets, pagination and honest
completeness, large-scan worker, live tail, `SearchSessions` tool with
browse-around and optional auxiliary-model summary, and CLI search on the same
layer. Parts **0023c (`crates/media`), 0023d (export/import/apply), 0023e
(budgets)** remain planned and are tracked as W2-09..W2-11.

## Requirements

### 0023a — `crates/history`: file snapshots, diffs, restore, git checkpoints

- R1. `crates/history` (`snapshot.rs`, `recorder.rs`, `limits.rs`) captures
  content-addressed pre/post images of files in the shared kernel blob CAS
  (`<home>/blobs`). `TurnRecorder::before_write` records each path's initial
  pre-image once per turn; `TurnRecorder::finish` captures final post-images
  and appends one `TurnRecord {turn_seq, files: [{path, before_hash?,
  after_hash?, op}]}` (`op` = `added|modified|deleted`) to
  `<session>/history/turns.jsonl`. Identical before/after hashes are deduped;
  files over `MAX_SNAPSHOT_BYTES` (4 MiB) are skipped; at most
  `MAX_TURN_FILES` (512) files per turn. `HistoryStore` reads/rewrites turns
  atomically and shares the CAS (`BlobStore`).
- R2. Tool/SDK wiring: `HistoryPort` gains `before_write(path)` and
  `restore(turn, paths, force)` (defaults preserve unavailable/fail-closed
  behavior). `Write`, `Edit` and `ApplyPatch` call
  `ToolContext::record_history_before` before mutating files. The SDK creates
  one `TurnRecorder` per prompt turn (`history_runtime::begin_turn`), attaches
  the port to `AgentConfig.history_port`, inherits it through
  `ToolContext`, and finalizes after the turn (`finish_turn`), appending
  `file_changed` per changed file plus a `turn_diff` summary and fail-open
  `note {phase: "history"}` on errors. Protocol event kinds add `file_changed`,
  `turn_diff`, `file_restored`. Bash turn diffs via touched files remain
  optional and are not recorded by this task.
- R3. Bounded diffs (`diff.rs`): line-level LCS diff (fallback remove+add over
  the cell budget) with `---`/`+++` headers and one bounded hunk;
  `diff_text`, `render_file_diff` (binary sides report
  `Binary file <path> changed`) and `turn_diff(store, turn, max_chars)` truncate
  to `max_chars` with a truncation marker (default `MAX_DIFF_CHARS` 16k).
- R4. Restore (`restore.rs`): `restore_turn(store, turn, paths, force, cwd)`
  targets the given turn or the latest recorded turn and all changed files or
  the selected paths (relative paths resolve against `cwd`). Preflight runs
  before any write: each needed pre-image blob must exist
  (`HistoryError::MissingSnapshot {turn, path}` — also for a requested path not
  in the turn), and without `force` each file's current BLAKE3 hash must match
  the recorded `after_hash` or the restore refuses atomically with
  `HistoryError::Drift`. With `force` (or no drift), pre-turn content is written
  atomically, files with no pre-image are deleted, and a `RestoreReport` lists
  `Restored`/`Deleted` outcomes. `parse_restore_args` parses
  `[turn] [--force]` in either order and rejects invalid input.
- R5. `RestoreFile` tool (`builtins/restore.rs`) is backed by the history port
  with `{turn?, paths?, force?}` (legacy `{path, content}` remains supported).
  `[experimental] file_restore = true` (env
  `OMNICODE_EXPERIMENTAL_FILE_RESTORE`, default false) gates the tool and
  `SessionHandle::restore_files`; when disabled the runtime registry omits
  `RestoreFile` and calls return a config error with the pinned disabled copy.
  `/restore [turn] [--force]` is a TUI slash command (also gated) and
  `SessionHandle` exposes `history_store`, `history_turns`, `history_status`,
  `history_diff`, `restore_files`, `export_with_history`; `Harness` exposes
  `export_session_with_history`. Optional history export adds
  `history.records` plus referenced `history.blobs` (hex) to the export
  document; an export without the flag has no `history` key.
- R6. Retention/maintenance (`retention.rs`, `HistoryStore`, `identity.rs`):
  `RetentionPolicy {max_turns}` (default 50) prunes oldest turns; records keep
  insertion order and `prune_records`/`HistoryStore::maintenance` return the
  pruned count; `status()` reports turns/files/referenced bytes/oldest/newest;
  maintenance acquires the exclusive `StoreLock` (`<root>/.lock`, typed
  `HistoryError::Locked` when held) and removes stale `.tmp*` files.
  `record_identity`/`read_identity` persist the worktree parent directory
  `dev`/`ino`; `orphan_prunable(identity, observed_parent, worktree_exists)`
  and `prune_orphan_stores(root)` delete an orphan store only when the worktree
  is absent AND its parent still exists with matching `dev`/`ino` — a missing
  or changed parent (unmounted/replaced volume) never wipes history.
  `GitCheckpointStore` is an optional git backend using a separate bare repo
  under `<root>/git` and shared refs `refs/omnicode/checkpoints/<label>`
  (`checkpoint`, `list`, `remove`, `available`), leaving the user repository
  index/worktree untouched.
- R7. Workspace additional directories: config `[workspace] additional_dirs`
  and project-local `.omnicode/local.toml` `[workspace] additional_dirs`
  (`config::workspace` read/write preserving other keys, atomic write).
  SDK `workspace::{additional_dirs, additional_dir_strings, local_dirs,
  add_dir}` combines/dedupes config + local entries and validates added
  directories. `PathPolicy::with_additional_roots` treats files under extra
  roots as inside (hard-deny/sensitive still win); `AgentConfig.additional_dirs`
  feeds the turn path policy; prompt input `additional_dirs` lists them in the
  environment section; TUI `/add-dir [path|list]` remembers project-local
  directories in `.omnicode/local.toml`.
- R8. Tests: `crates/history/tests/history.rs` (9: write/edit/restore +
  dedupe, created-file delete / deleted-file restore, drift refusal + force,
  typed missing snapshot/turn, retention pruning, bounded/binary diff + turn
  diff, restore argument parser, lock/maintenance/dev-ino matrix + orphan store
  pruning, git checkpoint refs when git is available);
  `crates/sdk/tests/history.rs` (2: end-to-end Write/Edit snapshots,
  `file_changed`/`turn_diff`/`file_restored` events, `RestoreFile` tool,
  drift/force, optional export, feature-flag gating); `crates/sdk/tests/
  workspace_dirs.rs` (1: local.toml persistence, path policy additional roots,
  prompt context); `crates/tui/tests/history_cmds.rs` (2: `/add-dir`
  persistence/listing, `/restore` flag gating + restore). Existing workspace
  tests remain green; prompt-surface fixtures regenerated for the new
  `RestoreFile` schema.


### 0023b — Search depth: FTS migration, session/global search, LLM summary, `SearchSessions`

- R9. Searchable text projection: only durable conversation text is indexed into
  `search_docs` (`doc_id, session_id, agent_id, seq, kind, role, ts, text`):
  user prompts (`prompt_submitted`, `steer_delivered`), assistant message text
  (`assistant_message`, not thinking) and tool outputs (`tool_result` bounded to
  `SEARCH_MAX_TOOL_OUTPUT_CHARS` = 8,000 chars). Notes, tool calls, deltas and
  other event kinds are not indexed. `search_fts` is an external-content FTS5
  table (`content='search_docs', content_rowid='doc_id'`, porter unicode61)
  kept in sync by insert/delete triggers; when FTS5 is unavailable the
  projection still works with a LIKE fallback. Opening an index created by the
  legacy `events_fts` schema drops that table, creates `search_docs`/
  `search_fts` and reindexes from the projected `events` table; `PRAGMA
  user_version` is set to `SEARCH_SCHEMA_VERSION = 2`. `Index::clear_projection`
  plus `SessionStore::rebuild_index` rebuild the whole projection (including
  search docs) from wire logs without duplicating rows.
- R10. `Index::search(&SearchQuery)` / `search_with_limits` query the projection.
  `SearchQuery` filters: `session_id`, `agent_id`, `project` (exact session
  `work_dir`), `kind` (`user|assistant|tool`, aliases accepted), inclusive
  `since_ms`/`until_ms`, `offset`, `limit` (default 20, max 100, query bounded
  to 512 chars). Hits carry `session_id`, `agent_id`, `seq`,
  `message_id = "<session_id>:<seq>"`, `kind`, `role`, `ts`, snippet with
  `[[...]]` markers around matched terms, and optional session title/work_dir.
  `SearchPage {hits, total, has_more, complete, reason?, offset, limit,
  live_tail}` reports exact `total`/`has_more` when complete; an empty query
  returns an empty complete page (`total: Some(0)`). Scan limits produce honest
  incomplete results: above `SEARCH_MAX_SCAN_DOCS` (50,000) documents the page
  is `complete: false, reason: "scan_budget_exceeded", total: None`; an expired
  wall-clock budget (`SEARCH_TIME_BUDGET_MS` = 2,000 ms, or
  `time_budget_ms = 0`) returns `complete: false, reason:
  "time_budget_exceeded"`. Above `SEARCH_LARGE_SCAN_DOCS` (5,000) documents a
  path-backed index runs the scan on a worker thread with its own SQLite
  connection; a worker panic yields `reason: "worker_failed"`.
  `Index::around(session_id, seq, window)` returns up to `window` indexed
  documents before and after `seq` plus the target (window max 20) as preview
  hits. `tail_hits` matches unindexed wire records in memory with the same
  filters/text rules, and `parse_message_id` splits `<session_id>:<seq>`.
- R11. SDK search layer (`crates/sdk/src/search.rs`): `search_store` queries
  the kernel projection directly; `Harness::search_sessions` /
  `search_sessions_with` search globally; `SessionHandle::search_sessions` /
  `search_sessions_with` / `search_sessions_text` search through the same layer
  and merge unindexed live-tail records of the open main agent (`seq` above the
  indexed watermark), sorting/deduplicating by `message_id`, updating
  `total`/`has_more` and reporting `live_tail`. Merging applies when the query is
  scoped to the open session or global and the requested window fits within the
  100-result page cap; the read-only merge never mutates the index.
- R12. `SearchSessions` tool (`builtins/search_sessions.rs`, read-only,
  concurrent-safe, registered in `builtins::register_all`) is backed by the
  host `SearchPort` (`SearchRequestView`/`SearchHitView`/`SearchResponseView` in
  `search_port.rs`; legacy `search_sessions(query, limit)` kept). Arguments:
  `query` (required unless browsing), `session_id`, `project`, `kind`,
  `since`/`until` (ISO date or unix seconds/milliseconds), `offset`, `limit`
  (1..100, default 20), `around` (message id `<session_id>:<seq>` or numeric
  seq in the current session), `window` (1..20, default 3), `summarize`
  (default false). Browse mode (`around`) returns surrounding indexed messages
  and sets `browse: true`. Search output lists each hit's message id, role,
  kind, timestamp, optional title and indented snippet, header with
  complete/incomplete status and total, and notes for `has_more`, live tail,
  summary or summary unavailability; metadata carries `browse`, `complete`,
  `total`, `offset`, `limit`, `has_more`, `live_tail`, `reason`, `hits` and
  `summary` presence. Validation rejects empty query without `around`, invalid
  `kind`, invalid bounds/limits and missing port (`session search is not
  available for this session`). The port is wired through
  `AgentConfig.search_port`, `ToolContext.search_port` (from `turn_facts`) and
  `SubagentSettings.search_port` for main and child agents.
- R13. Optional LLM-summarized recall: when `summarize: true` and the
  `[auxiliary.search_summary]` block is configured, `search_summary::summarize`
  resolves the auxiliary ladder (`AuxTask::SearchSummary`), sends the query plus
  up to 12 bounded hit excerpts (6,000-char prompt cap) through the shared
  `call_aux` observer funnel (no main-loop hooks) and returns the model's
  trimmed summary; failures fall through up to 3 candidates and are fail-open.
  When no route is configured the response keeps the hits and sets
  `summary_note = "search summary route is not configured (add
  [auxiliary.search_summary])"`; provider/summary errors set `summary_note =
  "search summary failed: ..."`; empty result sets "no matching messages to
  summarize". Hits are always returned.
- R14. CLI `omnicode session search <query>` uses the same SDK/kernel layer:
  flags `--limit`, `--offset`, `--session`, `--project`, `--kind`, `--since`,
  `--until`; prints `session_id<TAB>seq<TAB>role<TAB>kind<TAB>snippet` per hit
  and notes partial results/more pages on stderr. `omnicode session
  rebuild-index` replays all wire logs into the search projection.
- R15. Tests: `crates/kernel/tests/search.rs` (4: extraction + bounded tool
  output, legacy `events_fts` migration/reindex, filters/snippets/pagination/
  empty query, honest incomplete + worker + around + tail);
  `crates/kernel/src/search_text.rs` unit tests (5: extraction, bound, snippet,
  time bounds, casing/terms); `crates/kernel/src/limits.rs` pinned limits test;
  `crates/session/tests/search.rs` (1: full rebuild from wire logs after index
  wipe, rebuild idempotency, legacy search_events); `crates/sdk/tests/search.rs` (5:
  snippets/pagination/filters/empty query, live-tail merge without index
  mutation, SearchSessions tool + browse-around + validation, configured
  auxiliary summary with mock provider + observer event, unconfigured summary
  note). Prompt-surface fixtures regenerated for the new `SearchSessions`
  schema; existing workspace tests remain green.
