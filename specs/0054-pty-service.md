# 0054 — Persistent PTY service (0054a: service core)

Status: **0054a implemented 2027-01-01** (`crates/pty`); **0054b implemented 2027-01-01**
(controller/observer roles, attach tickets, daemon terminal routes, WS binary terminal frames).
TUI attach is not built (there is no terminal pane in the TUI yet).

Behavior reference: `.tmp/analysis/05-opencode.md` §8 (process daemon), rewritten not ported.

## Requirements

### 0054a — Service core

- R1. One `PtyService` owns multiple terminals (`crates/pty/src/service.rs`). Each terminal
  gets its own actor, reader, writer and waiter thread (`spawn`), started with
  `portable-pty`'s `openpty` + `CommandBuilder` (`command`, `args`, `cwd`, `env`, `rows`,
  `cols`, `scrollback`). Terminal identity is a service-generated `term-N` string, never a
  PID (`spawn_write_resize_snapshot_and_close_round_trip`).
- R2. Every queue is bounded by **bytes** (`limits.rs`, `queue.rs`): the writer queue
  (`WRITER_QUEUE_BYTES = 64 KiB`) accepts a prefix and reports `PtyError::Backpressure` when
  nothing fits, the actor's pending output forces a flush at `COALESCE_BYTES = 8 KiB`
  (`push_accepts_a_prefix_and_close_wakes_the_reader`,
  `shutdown_is_idempotent_and_backpressure_is_reported`).
- R3. VT state (`vt.rs`) is created, used and dropped on the actor thread only; it wraps
  `vt100::Parser` for the grid/cursor/checkpoint and scans OSC 0/2 titles itself (BEL or ST
  terminated). `resize` validates the size, resizes the PTY and the VT in one ordered actor
  command and replies with the authoritative post-resize checkpoint before any later output
  (`osc_titles_are_scanned_with_bel_and_st_terminators`,
  `vt_processes_text_resizes_and_keeps_user_title_precedence`,
  `resize_is_one_ordered_command_before_later_output`).
- R4. Status and events (`terminal.rs`): `PtyEvent::{Output{seq,data}, Title{title},
  Resized{rows,cols}, Eof, Exited{code}}`; child exit and PTY EOF are distinct events from the
  waiter and reader threads, and a snapshot reports `status` (`running{pid}` / `exited{code}` /
  `closed`), `eof` and `exit_code` separately
  (`child_exit_and_pty_eof_are_distinct_events`).
- R5. Raw replay tail (`replay.rs`): the last `REPLAY_BYTES = 256 KiB` of output with absolute
  byte offsets (`replay_start_offset`, `replay_end_offset`, `replay_truncated`); `replay_from`
  reads from an offset and marks `truncated` when the offset is older than the tail, clamping
  an offset ahead of the tail (`replay_keeps_absolute_offsets_and_marks_truncation`,
  `replay_tail_reports_offsets_and_truncation`).
- R6. Output coalescing: the actor buffers output until `COALESCE_BYTES` (8 KiB), until
  `COALESCE_MS` (1 ms) after the first pending byte, or until the next non-output command —
  whichever comes first — then processes the chunk through the VT, appends it to the replay
  tail and emits one `Output { seq }` with contiguous sequence numbers; subscribers that
  disconnected are dropped (`output_is_coalesced_and_sequence_numbers_are_ordered`).
- R7. Snapshots (`snapshot.rs`) are owned values only: metadata, `rows`/`cols`, cursor, plain
  screen text, VT checkpoint, replay offsets, `vt_title`/`user_title`/effective `title`
  (user rename wins; clearing it falls back to OSC 0/2), foreground process group from the
  TTY (`master.process_group_leader()`), status, EOF and exit code. Row reads return at most
  `FRAME_MAX_ROWS = 4096` rows and `ROW_READ_MAX_BYTES = 1 MiB` with a `truncated` flag
  (`row_reads_are_bounded_and_title_precedence_holds`).
- R8. Shutdown: `close(id)` kills the child, closes the writer queue, drops the actor channel
  and joins every worker; it is idempotent (a second close or an unknown id is `Ok`), and
  `shutdown()` closes every terminal (`shutdown_is_idempotent_and_backpressure_is_reported`).
  A Windows pipe transport is out of scope until a Windows host needs it; the service is
  Unix-only through `portable-pty`.

### 0054b — Controllers, observers, tickets, daemon routes

- R9. Roles (`crates/pty/src/controller.rs`): one controller and any number of observers per
  terminal. `attach(client, role)` grants `controller` only when the slot is free, otherwise
  `observer` (a re-attach keeps the existing role); `promote(client)` makes an attached client
  the controller and **demotes the previous controller to observer without detaching it**;
  `detach` frees the controller slot without auto-promotion; `role_of`/`controller`/`observers`
  report the table (`attach_grants_controller_first_then_observers_and_promotion_demotes`).
- R10. Observer bursts (`BurstBudget`): each subscriber has a bounded byte budget; a burst that
  does not fit answers `BurstVerdict::Disconnect` so a stalled observer is disconnected instead
  of buffering without bound (`burst_budget_accepts_within_capacity_and_disconnects_on_overflow`).
- R11. Attach tickets (`crates/pty/src/tickets.rs`): opaque 64-hex single-use tickets naming a
  terminal and a role, valid for 30 s (`TICKET_TTL_MS`); `consume` removes the ticket and
  rejects reuse or expiry, `purge` drops expired entries
  (`tickets_are_single_use_expiring_and_opaque`).
- R12. Daemon terminal routes (`crates/daemon/src/routes/terminals.rs`,
  `service/terminals.rs`, `terminal_models.rs`, `openapi_routes_terminals.rs`):
  `POST /api/v1/terminals` (interactive) `{command?, args?, cwd?, env?, rows?, cols?}` →
  snapshot; `GET /api/v1/terminals` (read) → `{terminals}`; `GET /api/v1/terminals/{id}`
  (read) → snapshot; `GET …/rows?start=&count=` (read) → bounded rows;
  `GET …/replay?offset=` (read) → raw replay tail from an absolute offset (reconnect);
  `POST …/input` (interactive) `{text?}` or `{data_base64?}` → `{written}` (a full writer queue
  is `409 conflict`); `POST …/resize` (interactive) `{rows, cols}` → `{rows, cols, checkpoint}`;
  `POST …/title` (interactive) `{title?}`; `POST …/tickets` (interactive) `{role?}` →
  `{ticket, expires_in_ms}`; `POST …/attach` (read) `{ticket, client?}` → `{role, snapshot}`
  (reusing a ticket is `401 unauthorized`, a ticket for another terminal `400`, an unknown
  terminal `404`); `POST …/promote` (interactive) `{client}` → `{client, role, controller,
  observers}`; `POST …/detach` (read) `{client}` → `{detached}`; `DELETE …/{id}` (interactive)
  closes (idempotent). The role table and tickets live in `TerminalService` on `DaemonState`
  (`terminal_routes_echo_resize_rows_replay_and_close`,
  `tickets_are_single_use_and_promotion_demotes_the_controller`,
  `terminal_input_validation_and_unknown_ids`).
- R13. WS terminal frames (`crates/daemon/src/routes/ws_terminal.rs`, `ws.rs`, contract
  `terminal_attach`/`terminal_detach` client frames and `terminal_attached`/`terminal_detached`
  server frames, AsyncAPI entries): a client sends `{"type":"terminal_attach","terminal_id",
  "ticket","offset"?}`; the ticket is consumed (reuse or a ticket for another terminal is an
  `error` frame), the client is attached with the granted role, `terminal_attached` carries
  `{terminal_id, role, snapshot}`, the raw replay tail from `offset` follows as one binary
  output frame with `seq 0`, and live PTY events are forwarded as binary frames. Binary layout
  `[kind: u8][id_len: u8][id][payload]`: server → client `0x01` output (`seq u64 BE`, bytes),
  `0x02` EOF, `0x03` exit (`code i32 BE`, `i32::MIN` = none), `0x04` resized (`rows u16 BE`,
  `cols u16 BE`); client → server `0x10` input (bytes), `0x11` resize (`rows`, `cols`).
  Input and resize are controller-only (`error` frame `forbidden_grant` otherwise); malformed
  binary frames answer `invalid_request` and keep the connection open; `terminal_detach`
  removes the role and replies `terminal_detached`; a dropped connection detaches every
  attached terminal (`binary_frames_round_trip_and_reject_garbage`,
  `ws_attach_echoes_binary_output_and_replays_from_offset`,
  `ws_ticket_reuse_and_unknown_terminals_are_rejected`). TUI attach is out of scope until the
  TUI has a terminal pane.

## Tests

- `crates/pty/src/{queue,replay,vt}.rs` unit tests (4): byte queue prefix/close, replay
  offsets/truncation, OSC title scanning (BEL/ST/unterminated/other codes), VT text/resize/
  title precedence/checkpoint.
- `crates/pty/tests/service.rs` (7, real PTY via `/bin/sh`): spawn/write/resize/snapshot/close
  round trip, child exit vs EOF, ordered resize before later output, coalescing and
  contiguous sequence numbers, replay offsets and truncation, bounded row reads and title
  precedence, idempotent shutdown and writer backpressure.
- `crates/pty/src/{controller,tickets}.rs` unit tests (3): attach/promote/detach roles, burst
  budget disconnect, single-use expiring tickets.
- `crates/daemon/tests/terminals.rs` (3): create/echo/rows/resize/replay/close with grants,
  ticket single-use + promotion demoting the previous controller, input validation and unknown
  terminal ids.
- `crates/daemon/src/routes/ws_terminal.rs` unit test (1): binary frame round trip and
  malformed frames.
- `crates/daemon/tests/terminals_ws.rs` (2): attach + binary echo + observer replay + detach;
  ticket reuse, terminal mismatch, controller-only input, malformed frames and unknown keys.
