# 0023 — Session history: file snapshots, search, media, export and budgets

Status: **0023a implemented 2026-12-29** — new `crates/history` (content-addressed
file snapshots, bounded diffs, restore, retention, store lock/orphan identity
guard, optional git checkpoints), SDK per-turn recording + `HistoryPort` +
history-backed `RestoreFile`, `file_restore` flag, `/restore` and `/add-dir`
TUI commands, workspace additional directories, and optional history export.
Parts **0023b (`SearchSessions`), 0023c (`crates/media`), 0023d
(export/import/apply), 0023e (budgets)** remain planned and are tracked as
W2-08..W2-11.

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
