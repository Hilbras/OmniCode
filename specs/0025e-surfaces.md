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

### 0025e-2 — Memory, tasks, cron, history, runtime

- R46. Memory (`routes/surfaces.rs`, `service/surfaces.rs`): `GET
  /api/v1/sessions/{id}/memory?scope=&status=&limit=` returns `{enabled, records, truncated}`
  from `sdk::memory_control::list_memories` for the session's workspace and session id (the
  store is on by default and the flag comes from the layered config, so disabling it through
  `PUT /api/v1/config` is honoured on the next request); `GET …/memory/{id}` returns one
  visible memory (`404` when missing or out of scope); `POST …/memory/{id}/confirm` raises an
  unverified memory to `trusted` (`confirmed`, `unchanged` with the reason, or `not_active`);
  `POST …/memory/{id}/forget` `{reason?}` invalidates it (`forgotten`/`not_active`). Memory
  writes belong to the tools; the daemon only lists, confirms and forgets. All three memory
  mutations are the SDK helpers the `/memory` TUI commands use, including their durable
  session events.
- R47. Tasks: `GET /api/v1/sessions/{id}/tasks?active_only=&limit=` lists the session's
  background tasks from the same shared `TaskManager` the tools use (empty list when none);
  `POST …/tasks/{task}/stop` stops one (`{stopped: false}` for unknown ids, matching the tool's
  idempotent stop).
- R48. Cron: `GET /api/v1/sessions/{id}/cron` returns `{jobs, next_fire_at}` (the closest of the
  job `next_fire_at` values) from the session's `CronPort`; `POST …/cron`
  `{schedule, prompt, recurring?}` validates through the same schedule parser the `CronCreate`
  tool uses and answers the job view (`400` for a rejected schedule); `DELETE …/cron/{job}`
  removes one (`404` for unknown ids).
- R49. History: `GET /api/v1/sessions/{id}/history?limit=` returns the recorded turns (most
  recent `limit`), their total and the store status; `GET …/history/{turn}` returns that turn's
  diff; `POST …/history/{turn}/restore` restores the turn's files but is refused with `400`
  unless the experimental file-restore flag is on (the same message the `RestoreFile` tool
  uses). `GET /api/v1/sessions/{id}/runtime` reports `{session_id, prompt_running,
  permission_mode, plan_mode, last_seq}` for a client that only needs the live flags.

### 0025e-3 — Plugins, GUI state, connections, debug

- R50. Plugins (`routes/plugins.rs`, `service/plugins.rs`): `GET /api/v1/plugins` (read)
  returns `{plugins, diagnostics, engine_host_version}` from `sdk::plugins_runtime` (installed
  list from `<home>/plugins/installed.json`, diagnostics from the contribution loader);
  `POST /api/v1/plugins` (admin) `{source_dir}` installs a local plugin directory through
  `plugins::sources::install_local` (validated manifest required, `400` otherwise);
  `PATCH /api/v1/plugins/{id}` (admin) `{enabled}` toggles; `DELETE /api/v1/plugins/{id}`
  (admin) uninstalls (`404` for unknown ids). Every mutation answers the refreshed list
  (`plugins_list_install_enable_disable_and_remove`).
- R51. GUI client state (`routes/gui.rs`, `service/gui_store.rs`): a small JSON object per
  home at `<home>/gui/state.json` (atomic 0600, at most 128 keys and 256 KiB). `GET
  /api/v1/gui/state` (read) returns `{values}`; `PUT` (interactive) replaces it; `GET|PUT|DELETE
  /api/v1/gui/state/{key}` reads, sets (a JSON `null` clears) and removes one key. Keys are
  `[A-Za-z0-9._:-]{1,64}`; a missing key is `404` (`keys_round_trip_are_bounded_and_null_removes`,
  `gui_state_round_trips_per_key_and_whole_object`).
- R52. Connections (`routes/connections.rs`, `service/connections.rs`): `GET
  /api/v1/connections` (read) composes the providers that are configured or hold a credential
  (`id`, `label`, `configured`, `has_key`, `denied`, `base_url`), the MCP servers (`name`,
  `transport`, `enabled`, `auth`, `oauth`, `pending`) and the managed account status
  (`region`, `base_url`, `has_token`, `has_api_key`) from the existing readers, so it cannot
  disagree with `/providers`, `/api/v2/mcp` or `/auth/session`
  (`connections_report_providers_mcp_and_account`).
- R53. Debug (`routes/debug.rs`, `service/debug.rs`): `/api/v1/debug/*` is admin-only and off
  by default; every handler answers `403 debug_disabled` unless `[daemon].debug = true` (read
  from the layered config per request, so `PUT /api/v1/config` enables it live) or
  `OMNICODE_DAEMON_DEBUG=1`. Endpoints: `GET /debug/subsystems` (home, addresses, feed
  `encoded` count, session counts, limits), `GET /debug/paths` (the files the daemon writes),
  `GET /debug/interactions` (pending approvals/questions, live connection count),
  `GET /debug/models?provider=&model=` (resolved model metadata),
  `GET /debug/sessions/{id}/events?limit=` (recent raw events + watermark) and
  `GET /debug/sessions/{id}/transcript?limit=`
  (`debug_routes_are_gated_off_by_default_and_admin_only_when_enabled`,
  `debug_routes_follow_the_environment_flag`).
- Config fix found by the tests: `known_sections()` now derives from the `Config` JSON schema
  rather than serialized defaults, so sections skipped when default (`daemon`, `models`,
  `enabled_providers`, …) accept a patch.

## Tests

- `crates/daemon/src/service/{fs,uploads}.rs` unit tests (5): policy verdicts and display paths,
  base64 decoding, basename validation, upload round trip/idempotency/traversal.
- `crates/daemon/tests/fs_routes.rs` (4): FS list/read/write with policy refusals (`outside`,
  `sensitive`, `hard_denied`), workspace add/list/remove and the new root taking effect, upload
  bounds/listing/download/traversal, and search over indexed plus live-tail events with filters,
  a 404 for an unknown session and the read grant.
- `crates/daemon/tests/surfaces_routes.rs` (3): memory list/confirm/forget with the enabled flag,
  the disable-then-enable path and the read grant; tasks list/stop, cron list/create/reject/
  delete and the runtime flags with `404`s for unknown sessions; history turns/diff and the
  file-restore gate.
- `crates/daemon/src/service/gui_store.rs` unit test (1): key round trip, bounds, null removal,
  atomic 0600 writes.
- `crates/daemon/tests/plugins_gui_debug_routes.rs` (5): plugin list/install/enable/disable/
  remove with grants, GUI state per key and whole object with 0600 file, connections view,
  the debug gate (off by default, live enable via config, admin only) and the environment flag.
