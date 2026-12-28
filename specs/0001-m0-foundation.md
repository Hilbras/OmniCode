# OmniCode v2 — M0 requirements (testable)

Status: implemented in M0 foundation crates. Each line maps to a test.

## Protocol (`crates/protocol`)

- R1. Wire records have `{v, seq, session_id, agent_id, kind, ts, payload, prev, hash}`.
- R2. `EventKind` table is unique and round-trips through `as_str`/`parse`; unknown kinds parse as `None` and are kept as strings.
- R3. Identifiers: session `[A-Za-z0-9._-]{1,128}`, agent `[A-Za-z0-9._-]{1,64}`, no `.`/`..`, no separators.

## Kernel (`crates/kernel`)

- R4. Append seals `seq = prev.seq + 1`, `prev = prev.hash`, `hash = blake3(canonical fields)`.
- R5. Scanning stops at the first corrupt line or broken hash link; nothing after it is accepted.
- R6. Repair truncates to the valid prefix, keeps a `.bak-<ts>` copy, and appends continue from the prefix.
- R7. SQLite projection (`rusqlite`, WAL) indexes sessions + events; FTS5 search works (LIKE fallback when FTS5 is absent).
- R8. Blob CAS is BLAKE3-addressed, idempotent, atomic (temp + rename).
- R9. Replay folds `session_created` (title), `session_renamed`, `prompt_submitted` (turn++),
  `approval_requested`/`approval_decided`, `session_undone` (turn--), and honours `upto_seq` cutoffs.
- R10. UTC formatter is exact for known instants (1970-01-01, 2023-11-14T22:13:20Z).

## Session (`crates/session`)

- R11. `create` writes `session.json`, an initial `session_created` event, and indexes it.
- R12. `fork(at_seq)` copies the prefix into a new session with a fresh valid chain and a `session_forked` marker.
- R13. `undo` appends a `session_undone` marker and decrements the projected turn count.
- R14. `export`/`import` round-trip preserves every record (re-chained under the new id).
- R15. Deleting `index/omnicode.db` and calling `rebuild_index` restores every session and event from wire logs.
- R16. Invalid identifiers are rejected everywhere.

## Config (`crates/config`)

- R17. Defaults are safe: permission mode `auto`, sandbox enabled, hard-deny includes `~/.ssh`, `~/.aws`, `~/.gnupg`, `.env*`.
- R18. Unknown TOML fields are rejected.
- R19. Merge order managed > project > global; the managed tier is unoverridable.

## CLI (`apps/cli`)

- R20. `omnicode version|doctor|session ...` runs against `--home` / `OMNICODE_HOME` / `~/.omnicode`.

## Guards

- R21. File-size guard (≤400 lines), legacy-naming guard, layering guard (`cli → session → kernel → protocol`).
- R22. `cargo deny check advisories bans` and `cargo audit` pass with zero advisories.
