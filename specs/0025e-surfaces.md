# Daemon — FS, workspaces, uploads, search, tasks, history, plugins, GUI and debug (0025e)

Continuation of `specs/0025-daemon.md` (W3-05). Parts land in three commits; this file grows
with them.

## Requirements

### 0025e-1 — Filesystem, workspaces, uploads, search

- R42. Filesystem routes (`routes/fs.rs`, `service/fs.rs`): `GET /api/v1/sessions/{id}/fs?path=`
  lists one directory (workspace-relative paths, `dir`/`file`/`symlink`/`other`, size, a
  `sensitive` flag, sorted dirs-first, at most 2000 entries with `truncated`);
  `GET /api/v1/sessions/{id}/fs/file?path=` reads one UTF-8 file up to 2 MiB (binary and larger
  files are `400`); `PUT /api/v1/sessions/{id}/fs/file` writes one file atomically (temp file +
  rename, parents created, `overwrite: true` required to replace, `409 conflict` otherwise).
  Every path is resolved through the same `PathPolicy` an agent tool gets
  (`PathPolicy::new(work_dir, home, permissions.hard_deny)` plus
  `workspace::additional_dirs_trusted`), so a path is only allowed when `check()` returns
  `Inside`; `Outside`, `HardDenied` and `Sensitive` answer `403 forbidden_path` with
  `details.verdict`, and `sensitive_refusal` supplies the same wording the tools use
  (`inside_paths_pass_and_outside_hard_denied_or_sensitive_are_refused`,
  `display_paths_are_relative_and_slash_separated`,
  `fs_list_read_write_enforce_the_path_policy`). Reads are `read` grant; writes are
  `interactive`.
- R43. Workspace routes (`routes/workspaces.rs`, `service/workspaces.rs`):
  `GET /api/v1/sessions/{id}/workspaces` returns `{work_dir, additional_dirs, local_dirs}`;
  `POST` adds a directory exactly like `/add-dir` (`omnicode_sdk::workspace::add_dir`, which
  canonicalizes, requires a directory, dedupes and writes `<work_dir>/.omnicode/local.toml`);
  `DELETE ?path=` removes one project-local entry. Newly added roots immediately count for the
  FS routes because both build the policy from `additional_dirs_trusted`
  (`workspaces_add_list_and_remove_local_dirs`).
- R44. Uploads (`routes/uploads.rs`, `service/uploads.rs`): `POST
  /api/v1/sessions/{id}/uploads` takes `{name, data_base64}`, rejects non-basenames and
  non-base64 (`400`), decodes to at most `min(8 MiB, 3/4 · ([daemon].max_body_bytes − 4 KiB))`
  so the configured body limit is the real cap, stores under `<home>/uploads/<session>/` with a
  deterministic content id (identical bytes + name are idempotent) and a 0600
  `upload.json` sidecar, and caps 200 uploads per session (`409`). `GET …/uploads` lists the
  stored views (`id`, `name`, `bytes`, `path`); `GET …/uploads/{upload}` returns the bytes as
  `application/octet-stream` with a `Content-Disposition` filename. Session ids are validated as
  plain directory names and upload ids as hex, so neither can traverse
  (`base64_decodes_padded_input_and_rejects_garbage`, `names_are_basenames_only`,
  `uploads_round_trip_per_session_and_ids_are_stable`,
  `uploads_are_bounded_listed_and_downloaded`).
- R45. Search (`routes/search.rs`): `GET /api/v1/search` maps its query onto the kernel
  `SearchQuery` (`text`, `session_id`, `agent_id`, `project`, `kind` via `SearchKind::parse`,
  `since_ms`, `until_ms`, `offset`, `limit` clamped to 100) and answers `{query, hits, total,
  has_more, complete, reason, offset, limit, live_tail}`. A session-scoped search goes through
  that session's `SessionHandle` so unindexed live-tail events are merged; the global form uses
  the index-only `Harness` search. Unknown sessions answer `404 not_found`
  (`search_finds_indexed_and_live_tail_events`).

## Tests

- `crates/daemon/src/service/{fs,uploads}.rs` unit tests (5): policy verdicts and display paths,
  base64 decoding, basename validation, upload round trip/idempotency/traversal.
- `crates/daemon/tests/fs_routes.rs` (4): FS list/read/write with policy refusals (`outside`,
  `sensitive`, `hard_denied`), workspace add/list/remove and the new root taking effect, upload
  bounds/listing/download/traversal, and search over indexed plus live-tail events with filters,
  a 404 for an unknown session and the read grant.
