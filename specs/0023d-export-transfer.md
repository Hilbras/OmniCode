# Session history — export/import/apply, revert and transfer (0023d)

Continuation of `specs/0023-history.md` (W2-10).

## Requirements

### 0023d — Export/import/apply, revert/transfer, add-dir/workspace

- R23. ZIP export (`SessionStore::export_archive`, `ExportOptions {output,
  include_blobs, include_global_log, password?}`): archive layout
  `manifest.json` + `meta.json` (SessionMeta) + `state.json` (main replay
  state) + `agents/<agent>/wire.jsonl` for every agent (raw bytes,
  hash-chain intact; `agents/main/wire.jsonl` required) + plan files under
  `plans/` and `agents/<agent>/plans/` (symlinks skipped) + `history/turns.jsonl`
  when present + `logs/session/omnicode.log` when present +
  `logs/global/omnicode.log` when `include_global_log` and the home log exists.
  `include_blobs` adds `<home>/blobs/<hash>` for every before/after hash
  referenced by `history/turns.jsonl` after validating each hash is 64 hex and
  resolving it from the CAS. `manifest.json` (`ArchiveManifest {format:
  "omnicode.session.archive/1", kind, exported_at, omnicode_version,
  wire_protocol_version, session_id, title, work_dir, include_blobs,
  include_global_log, encrypted, entries:[{path, bytes, blake3}], blobs}`)
  lists every other member sorted by path with BLAKE3 digest and size. The ZIP
  is written through a sibling temp file and renamed atomically (temp removed
  on failure); duplicate paths are refused; `ExportResult {path, manifest,
  encrypted}` is returned.
- R24. ZIP import (`import_archive(path)`/`import_archive_bytes`,
  `ImportOptions {force, password?}`): detects the encrypted envelope and
  requires/decrypts the password; rejects unsafe paths (absolute, `..`, `\`,
  NUL), duplicate ZIP entries, unlisted entries, missing manifest entries,
  size mismatches and BLAKE3 mismatches (`HashMismatch {path, expected,
  actual}`). Verifies format `omnicode.session.archive/1`, refuses debug
  archives (`Unsupported`), requires `meta.json`, matching `manifest
  session_id`, valid `state.json` JSON and `agents/main/wire.jsonl`, and
  validates every `agents/<agent>/wire.jsonl` line: UTF-8, session/agent ids,
  sequential `seq` from 1 and `chain::links` hash-chain continuity. Only
  session, state, plan, history, wire, blob and ignored log paths are allowed.
  Blobs are verified against their filename hash and written to the shared CAS
  idempotently. Existing session id is a typed `ImportConflictError {kind:
  "session_id"}` unless `force`; extraction stages into
  `<home>/sessions/.import-<id>-<unique>`, swaps with backup/rename under the
  session directory (old directory backed up, restored on rename failure),
  then deletes/upserts the index row and inserts all validated events
  (`ImportResult {meta, entries, blobs, events}`). Imported `session.json` is
  the exact archived metadata, wires and plan/history bytes are byte-identical,
  so event hashes/chain survive a round-trip.
- R25. Encrypted exports (`crypto.rs`): envelope = magic `OMNICODE-ENC1\n` +
  16-byte random salt + 24-byte random nonce + XChaCha20-Poly1305 ciphertext
  (16-byte tag appended), key derived with Argon2id (`Argon2::default()`) from
  the password and salt using OS RNG (`getrandom`). Missing password on import
  is `PasswordRequired`; wrong password or tampered ciphertext is
  `WrongPassword`; `is_encrypted` detects the magic.
- R26. Debug ZIP (`export_debug_zip`, `ARCHIVE_KIND_DEBUG = "debug"`): session
  entries without raw logs, re-encoded logs under `debug/logs/session.log`
  (when a session log exists) and `debug/logs/global.log` (when
  `include_global_log` and home log exists) redacted, `debug/config.toml`
  (config secrets redacted: sensitive keys containing token/secret/password/
  passwd/api_key/apikey/authorization/cookie/credential/private_key become
  `<redacted>`, hook `env` table values become `<redacted>`, all string values
  pass token-pattern redaction; malformed TOML falls back to text redaction)
  and `debug/environment.json` (`version`, `os`, `arch`, `profile`, `env`
  containing only `OMNICODE_*`, `SHELL`, `TERM`, `LANG`, `LC_ALL` with
  secret-like names redacted and values token-redacted). Debug archives
  cannot be imported as sessions (`Unsupported`).
- R27. Portable transfer (`transfer.rs`/`transfer_util.rs`): `SessionTransfer
  {format:"omnicode.session.transfer/1", exported_at, sanitized, session:
  TransferSession, messages:[TransferMessage {seq, kind, ts, payload}], tools:
  [TransferToolMeta {name, calls, errors}], skills:[TransferSkillMeta {name,
  activations}], project: TransferProject {work_dir}}`. `export_transfer(id,
  sanitize)` collects main-agent events, tool call/error counts from
  `tool_result` events and skill activation counts from `Skill` tool calls;
  `sanitize` recursively redacts sensitive JSON keys and token-shaped secrets
  (`authorization: bearer`, `api_key=`, `sk-…`, `token=`, `x-api-key`) in
  strings. `parse_transfer`/`read_transfer` validate format and session id.
  `import_transfer(transfer, target_id?, force)` creates a new session at the
  target id (default source id; conflicting existing id returns typed
  `ImportConflictError {kind:"session_id"}` unless `force` replaces it) and
  replays messages through `WireLog`. `apply_transfer(target_id, transfer)`
  merges into an existing session: same-seq event with identical kind/payload
  is skipped, same-seq differing content returns `MessageConflictError
  {message_id:"<target>:<seq>", message}`, other messages append; an empty
  target `work_dir` is filled from `transfer.project.work_dir` (project
  upsert); returns `ApplyTransferReport {session_id, appended, skipped,
  project_updated}`. Typed errors live in `SessionTransferError`
  (`ImportConflict`, `MessageConflict`, `PasswordRequired`, `WrongPassword`,
  `InvalidArchive`, `HashMismatch`, `Unsupported`, `SessionNotFound`, io/json/
  zip/kernel/crypto).
- R28. Revert staging (`session::revert` + `sdk::revert`):
  `plan_revert_stage(records, requested_turn?, files)` counts
  `prompt_submitted` turns; an explicit turn must not exceed the current turn
  and yields `RevertBoundary::Turn`, otherwise the last successful
  `ExitPlanMode` tool result or `note {plan_exited:true}` yields
  `RevertBoundary::Plan`; absent both is `RevertError::NoBoundary`.
  `RevertPlan {current_turn, target_turn, boundary, undo_count, files,
  restore_turn? (`target_turn + 1` when files and undo_count > 0)}`.
  `SessionStore::record_revert_markers` appends `undo_count` `session_undone`
  markers (`{revert:true, target_turn, boundary, remaining}`) plus one
  `note {kind:"session_reverted", ...}`. `SessionHandle::revert(RevertRequest
  {turn?, files (default true), force (default false)})` (also
  `Harness::revert_session`) captures a pre-revert CAS snapshot of each
  affected path (`PreRevertSnapshot {path, existed, hash?}`), computes the
  composite pre-image across all history turns with `turn_seq >=
  restore_turn` (earliest before_hash per path, latest after_hash for drift),
  preflights missing snapshots (`MissingSnapshot`) and drift (`Drift` unless
  force) before any write, writes restored files atomically and deletes files
  with no pre-image, concatenates bounded `turn_diff` output for the undone
  turns into `files_diff`, then records markers. `files: false` skips
  snapshots/restore/diff (`files_applied:false`); no recorded history turns
  yields `files_applied:false` with a note; `RevertReport` carries plan,
  snapshots, restored, deleted, files_diff, files_applied and note.
- R29. CLI: `SessionCmd` adds `export-zip <id> [--output/-o] [--include-blobs]
  [--no-include-global-log] [--encrypt]`, `export-debug <id> [--output]
  [--no-include-global-log]`, `import-zip <file> [--force]`,
  `transfer-export <id> [--output] [--sanitize]`, `transfer-import <file>
  [--target ID] [--apply] [--force]` and `revert <id> [--turn N] [--no-files]
  [--force]`. `--encrypt` and encrypted `import-zip` read
  `OMNICODE_EXPORT_PASSWORD` (missing password is an error); default ZIP names
  are `omnicode-export-<short>-<ms>.zip` / `omnicode-debug-…`. The session
  command dispatch lives in `session_cmd.rs`, archive actions in
  `session_archive.rs`.
- R30. Tests: `crates/session/src/crypto.rs` (2: roundtrip/wrong password/
  tamper, non-encrypted rejection); `crates/session/src/revert.rs` (2: plan
  boundary, explicit turn/errors); `crates/session/tests/archive.rs` (4: ZIP
  round-trip preserving meta/events/hashes/plans/blobs/logs + conflict/force,
  encrypted round-trip/password errors, tamper hash mismatch/debug rejection,
  debug redaction); `crates/session/tests/transfer.rs` (1: sanitize, tools/
  skills metadata, import conflict, apply duplicate/append/project upsert and
  message conflict); `crates/sdk/tests/archive.rs` (3: staged revert plan
  boundary/snapshot/restore/delete/diff + drift/force, files:false + explicit
  turn/no boundary, SDK archive/transfer conflict codes + encrypted ZIP
  roundtrip + debug zip). Existing workspace tests remain green.
