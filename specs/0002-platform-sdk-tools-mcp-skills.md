# OmniCode platform — SDK / tools / MCP / skills (testable requirements)

Status: implemented 2026-12-21. Tests: `cargo nextest run --workspace` (71 passing).

## Tools (`crates/tools`)

- T1. `ToolMeta` carries name, aliases, description, JSON-Schema parameters, readOnly, destructive,
  concurrentSafe, sideEffect, disclosure, maxOutputBytes, stopTurnOnSuccess.
- T2. Registry resolves canonical names + aliases; explicit alias registration refuses unknown targets/dupes;
  `provider_schema()` emits `[{name, description, parameters}]`.
- T3. `validate_against` checks required fields, types, enums, and rejects non-object args.
- T4. `accesses_conflict` detects overlapping read/write, recursive dirs, and `All`.
- T5. Builtins registered: Read, Write, Edit, ApplyPatch, Glob, Grep, Bash, TodoRead, TodoWrite,
  AskUserQuestion, SelectTools, RestoreFile (and Skill when a catalog is bound).
- T6. Read returns line-numbered output with offset/limit; Write creates parent dirs; Edit requires a
  unique match unless `replace_all`; ApplyPatch supports Add/Update/Delete hunks and rejects ambiguous hunks.
- T7. Glob/Grep respect `.gitignore`, cap results; Bash reports exit code + stdout/stderr and times out.
- T8. Validation/unknown-tool errors are returned as `ToolResult::is_error`, never panics.
- T9. Scheduler dedupes identical `(name, args)` calls and serialises conflicting accesses.
- T10. `truncate` enforces a char cap, appends a truncation note, and spills the full output to a
  BLAKE3-addressed file when a spill root is given.
- T11. A `ToolResult` carries `output, is_error, truncated, spill, stop_turn, note`.

## Skills (`crates/skills`)

- S1. Frontmatter requires `name` + `description`; optional `when_to_use`, `allowed-tools`,
  `disallowed-tools`, `disable-model-invocation`, `user-invocable`, `argument-hint`, `version`, `license`,
  `model`, `triggers`; unknown keys preserved in `extra`.
- S2. Parser fails closed on missing/invalid frontmatter, name≠dir, description > 1024 chars, body > 100 KB.
- S3. Roots: configured extras > project dirs (walk up to `.git`, `.omnicode/skills` before `.agents/skills`)
  > user (`~/.omnicode/skills`, `~/.agents/skills`).
- S4. Higher-priority root shadows a same-name skill; same-priority identical content dedupes;
  same-priority different content is reported `ambiguous` and refused.
- S5. Symlink escapes outside a root are skipped.
- S6. Trust: user/builtin = trusted; project/plugin/extra = untrusted.
- S7. Catalog prompt lists model-invocable skills; over budget falls back to names + paths.
- S8. Activation wraps the body in `<skill-content name source trust>` and emits a `skill_activated` record;
  unknown skill → `None`.
- S9. Static scan flags injection/exfiltration/destructive/persistence/network/credential patterns;
  `is_risky` marks exfiltration/injection/destructive as blocking.
- S10. `skills-lock.json` hashes SKILL.md with BLAKE3; `verify` reports Missing/Changed/Added.

## MCP (`crates/mcp`)

- M1. Config parses explicit (`transport: stdio|http|sse`) and shorthand (`command` / `url`) forms plus
  `mcpServers` maps; `enabled_tools`/`disabled_tools` gate `tool_allowed`.
- M2. Tool names are `mcp__server__tool`, ≤ 64 chars, stable hash suffix when truncated; `is_mcp_tool_name`
  / `split_tool_name` round-trip.
- M3. Endpoint policy refuses non-http(s), localhost, loopback/private/link-local/CGNAT/ULA IPs and
  unresolved hosts unless `allow_private_network`; redirects are rechecked.
- M4. Command policy refuses workspace-relative/inside paths unless `allow_workspace_command`; empty
  command is rejected.
- M5. Grants: deny always wins; allow/ask matching more than one claimant is `Ambiguous` (refused);
  otherwise Allow/Ask/Unmatched as declared.
- M6. Stdio transport speaks newline-delimited JSON-RPC 2.0 to a child process, enforces env sanitization,
  request timeouts, stderr tail capture, notification queue, and kills the child on close.
- M7. Client performs `initialize`, negotiates capabilities, lists tools with cursor pagination, calls
  tools with timeouts, supports resources/prompts/ping/close.
- M8. Pool tracks statuses (`connected|disabled|disconnected|failed|untrusted`), discovers tools on
  connect, records last error, refuses disabled/unknown servers, closes all.
- M9. In-process MCP server exposes `initialize`, `tools/list`, `tools/call`, `ping` over an in-process
  transport (SDK-embedded tools).
- M10. OAuth token store: file-backed `TokenStore` with 0600 perms and expiry check (flow lands with M2).

## SDK (`crates/sdk`)

- K1. `Harness` opens a store: create/get/list/fork/export/import sessions; `tools_catalog` and
  `skills_catalog(cwd)`.
- K2. `SessionHandle`: prompt, append_event, events, events_after(after, filter), last_seq, rename, undo,
  export, set_permission (validated), set_model, compact, cancel; `on_event` streams appended events.
- K3. Cursor replay: `events_after(after)` returns `seq > after` in order; `EventFilter` filters by kind.
- K4. Approvals: `ApprovalRequest/Response/Decision`, `ApprovalHandler`, `QuestionHandler`; default
  `deny_all` is fail-closed.
- K5. `SdkError` envelope: code, category (config/runtime/internal), retryable, session_id, turn_id,
  stderr_tail; kernel errors map to typed codes.
- K6. `Capabilities` advertises protocol version + features; `Method` table round-trips; JSON-RPC
  request/response envelopes + standard error codes.
- K7. `Dispatcher` serves every method (`capabilities`, `session.*`, `events.after`, `approval.respond`,
  `tools.list`, `skills.list`, `skill.activate`); unknown method → typed `method_not_found`.
- K8. `MemoryChannel` (in-process) and `StdioChannel::serve_stdio` (line-delimited JSON-RPC) share the
  same dispatcher.
- K9. `schema::contract_schema()` emits JSON Schema (with `$defs`) for the core SDK types;
  `schema_to_typescript` renders self-contained TS (interfaces + enum unions); `write_or_check` writes
  `specs/sdk/sdk-contract.json` + `sdk-types.ts` and fails on drift with `--check`.
