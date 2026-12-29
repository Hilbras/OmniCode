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
layer. **0023c implemented 2026-12-29** — `crates/media` image decode/resize/
crop/budget compression, video limits and typed frame-extraction fallback,
`[image]` config + env overrides, model capability metadata, the
`ReadMediaFile` tool with CAS blob storage and capability gating. **0023d
implemented 2026-12-29** — ZIP export/import with hash manifest, optional
history blobs and global log, Argon2id + XChaCha20-Poly1305 encrypted exports,
debug ZIP redaction, portable session transfer with sanitize and typed
import/message conflicts, and staged revert (plan boundary → snapshot →
composite restore → diff, `files:false`). **0023e implemented 2026-12-30** —
`[budgets]` session/agent limits and pricing, per-session/turn/agent usage
accounting, typed `budget_reached` stops, `GetContextRemaining` budget lines
and `NewContextWindow` end-of-turn fresh-window compaction.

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


### 0023c — `crates/media` + `ReadMediaFile`

- R16. `crates/media` (new leaf crate): pinned `limits.rs` (`MAX_IMAGE_EDGE_PX`
  2000, `DEFAULT_READ_BYTE_BUDGET` 256 KiB, `DEFAULT_INLINE_IMAGE_BYTE_BUDGET`
  3.75 MiB, `MAX_IMAGE_DECODE_BYTES` 64 MiB, `MAX_DECODE_PIXELS` 100M,
  `MAX_MEDIA_BYTES`/`MAX_MEDIA_MEGABYTES` 100 MB, `MEDIA_SNIFF_BYTES` 512,
  `JPEG_QUALITY_STEPS` `[80,60,40,20]`, `FALLBACK_EDGES_PX`
  `[2000,1000,768,512,384,256]`, `PNG_RESCALE_FLOOR_PX` 1000, full-resolution
  JPEG quality 90, video frame byte cap 64 MiB); typed `MediaError` variants
  with `render(path)` model-facing copy (empty, 100 MB cap, decode-limit
  guidance, pixel-limit guidance, unsupported format conversion guidance,
  decode/encode errors, `Budget` "create a smaller copy" guidance,
  `FullResolutionTooLarge`, `RegionBudget`, invalid/out-of-bounds region,
  video frame extraction unavailable guidance, io/invalid argument);
  `detect_file_type` magic sniffing for PNG/JPEG/GIF/WebP/BMP/TIFF/ICO and
  AVIF/HEIC/HEIF images, MP4/QuickTime/WebM/AVI/ASF videos, extension,
  fallbacks, SVG/text detection and unknown binary classification;
  `extract_video_frame`/`extract_video_frame_with` invoking `ffmpeg`
  (`OMNICODE_FFMPEG` override) with `-frames:v 1` PNG output, stderr/status
  errors and frame byte cap.
- R17. Image processing (`image.rs` + `codec.rs`): `process_image(bytes, mime,
  ImageReadOptions)` supports PNG, JPEG, WebP and GIF (first frame). Default
  reads return `Untouched` when `bytes <= read_byte_budget` and longest edge
  `<= max_edge_px`; otherwise decode (100M-pixel guard), fit the longest edge
  (triangle resample), and encode within `read_byte_budget` using the PNG-best
  pass (source non-JPEG), PNG rescale down to the 1000 px floor, JPEG quality
  ladder and fallback edges; a payload that cannot fit returns typed
  `MediaError::Budget` (never the original image). Region reads decode the
  source (64 MiB decode cap), validate original-pixel coordinates (width/height
  >= 1, origin inside bounds, width/height clamped to the image) and return
  `Crop`: with `full_resolution` encode lossless (PNG) or JPEG quality 90
  without downscaling and enforce the inline budget (`RegionBudget`); without
  it fit `max_edge_px` and encode within the inline budget (`resized` reports
  whether scaling occurred). Whole-image `full_resolution` returns original
  bytes when `<= inline_byte_budget` (`Full`, no downscaling) or
  `FullResolutionTooLarge` otherwise. Results carry delivered mime, dimensions,
  original dimensions/bytes, final bytes, delivery kind, region, resized and
  changed flags.
- R18. Config `[image]` (`crates/config/src/image.rs`, `Config.image`,
  `ImageSection {max_edge_px?, read_byte_budget?}` with defaults 2000 /
  262144, unknown fields rejected, `merge_from` for global/project and managed
  wholesale section replacement). `resolve()` applies env overrides
  `OMNICODE_IMAGE_MAX_EDGE_PX` and `OMNICODE_IMAGE_READ_BYTE_BUDGET` (positive
  values win; invalid zero/non-numeric ignored) and returns
  `ResolvedImageConfig`.
- R19. Model capability metadata: `providers::capabilities::{ModelCapability
  {image_in, video_in}, model_capability(provider, model)}` — Gemini families
  get image+video; Claude 3/4, GPT-4o/4.1/4.5/5, o3/o4, LLaVA, Pixtral,
  Qwen-VL, InternVL, MiniCPM-V, GLM-4V, Phi vision/multimodal, Llama vision/4
  and Grok vision families get image-only; text-only/embedding models get none.
  SDK `media_runtime::capabilities_for(home, provider, model)` prefers an
  optional `<home>/cache/models-dev-capabilities.json` metadata cache
  (`{provider: {model: {image_in, video_in}}}` with exact/base/prefix and
  any-provider fallback) and otherwise uses the built-in metadata.
- R20. Tools `media_port.rs` (`MediaRegion`, `MediaRequest {path, region?,
  full_resolution, image_in, video_in}`, `MediaResponse {kind, mime, width,
  height, original_width, original_height, original_bytes, bytes, blob_hash,
  delivery, region?, resized, changed}`, `MediaPort` with `read` and legacy
  `read_media`). `ReadMediaFile` (`builtins/media.rs`, registered in
  `register_all`; 43 builtins) is read-only, concurrent-safe, schema
  `{path, region? {x,y,width,height}, full_resolution?}`, validates path,
  region integers/ranges and boolean, refuses missing/non-file/empty files and
  files over 100 MB from metadata before reading, requires
  `model_image_in`/`model_video_in` tool-context facts (typed capability
  message when neither), respects sensitive-path refusal without a path policy,
  calls `MediaPort::read`, renders a `<system>` note (kind, mime, original
  size, original dimensions, delivery instructions including downsampling
  region guidance/crop coordinate offsets/full/frame, blob hash, read-back
  reminder) and returns metadata `{kind, mime, width, height, original_width,
  original_height, bytes, original_bytes, blob_hash, delivery, region?,
  resized, changed}`.
- R21. SDK `media_runtime.rs`: `SessionMediaPort` reads `[image]` config,
  enforces the metadata caps, sniffs via `detect_file_type`, rejects text
  (`Use Read`) and unknown files, enforces image/video capability messages per
  detected kind, rejects `region`/`full_resolution` for video, processes images
  with configured `max_edge_px`/`read_byte_budget` (inline budget constant),
  extracts a first video frame and processes it as PNG, stores the processed
  payload in the shared `<home>/blobs/<BLAKE3>` CAS via `BlobStore` and
  returns the response; `read_media` legacy helper renders a summary.
  `AgentConfig.media_port` flows to `ToolContext.media_port` via
  `turn_facts`; `SubagentSettings.media_port` propagates to child configs and
  child `extra_facts` get `model_image_in`/`model_video_in` from the binding
  provider/model. `runtime_turn` calls `media_runtime::attach_turn`, which sets
  the media port, inserts `model_image_in`/`model_video_in` facts from
  `capabilities_for` and removes `ReadMediaFile` from the main registry when
  the model accepts neither (the subagent base registry is cloned before
  removal so capable children can still use it; unsupported child models get
  the typed error).
- R22. Tests: `crates/media/tests/media.rs` (7: PNG/JPEG/GIF/WebP decode,
  resize/budget, region/full-resolution, budget failure copy, corrupt/empty/
  unsupported + limit messages, type detection + video unavailable, crop/full
  budget errors) + `limits.rs` pinned test; `crates/config/src/image.rs` unit
  tests (3: pinned defaults, merge, env overrides) + `crates/config/tests/
  image.rs` (3: parse/resolve, unknown field rejection, layer merge/managed);
  `crates/providers/src/capabilities.rs` unit test; `crates/sdk/tests/media.rs`
  (3: ReadMediaFile resize/crop/full/CAS dedupe, typed errors/100 MB cap,
  capability metadata/cache/registry gating/port checks). Prompt-surface
  fixtures regenerated for `ReadMediaFile`; existing workspace tests remain
  green.


Part 0023d (export/import/apply, revert/transfer) requirements live in
`specs/0023d-export-transfer.md`; part 0023e (budgets, context tools, usage
accounting) requirements live in `specs/0023e-budgets.md`.
