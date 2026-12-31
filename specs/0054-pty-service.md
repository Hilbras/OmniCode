# 0054 — Persistent PTY service (0054a: service core)

Status: **0054a implemented 2027-01-01** (`crates/pty`). 0054b (controllers, observers, tickets,
daemon routes, TUI attach) remains TODO.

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

## Tests

- `crates/pty/src/{queue,replay,vt}.rs` unit tests (4): byte queue prefix/close, replay
  offsets/truncation, OSC title scanning (BEL/ST/unterminated/other codes), VT text/resize/
  title precedence/checkpoint.
- `crates/pty/tests/service.rs` (7, real PTY via `/bin/sh`): spawn/write/resize/snapshot/close
  round trip, child exit vs EOF, ordered resize before later output, coalescing and
  contiguous sequence numbers, replay offsets and truncation, bounded row reads and title
  precedence, idempotent shutdown and writer backpressure.
