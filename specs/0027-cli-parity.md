# 0027 — CLI parity (0027a: subcommands; 0027b: flags and prompt modes)

Status: **0027a and 0027b implemented 2027-01-01** (`apps/cli` command surface and root
flags/prompt modes).

Behavior reference: `.tmp/plan/archive/17-cli-tui.md` Part A (behavior only; nothing ported).

## Requirements

### 0027a — Subcommands

- R1. Command definitions live in `apps/cli/src/cli_commands.rs` (`Cli`, `Commands`, `ToolsCmd`,
  `SkillsCmd`); `main.rs` parses, dispatches per group module and returns an exit code (0 on
  success, 1 on `error: …` printed to stderr, 2 on clap parse/conflict errors). Existing
  commands (`version`, `doctor`, `session *`, `tools list`, `skills list|prompt`, `sdk *`,
  `prompt`, `login`, `logout`, `web`, hidden `daemon`) are unchanged.
- R2. `provider` (`provider_cmd.rs`) delegates to the daemon provider services
  (`providers_edit::{add,update,remove}`, `providers_view::list`) so the CLI, daemon and TUI
  agree on validation and storage: `config.toml` entry + 0600 `credentials.json`:
  - `provider list [--json]` lists presets and configured providers (`id`,
    configured/preset, key/no-key, wire, auth, models count, label, base URL);
  - `provider add [ID] --base-url URL [--wire …] [--auth …] [--header …] [--api-key KEY|-]
    [--api-key-env VAR] [--models a,b] [--allow-private-network]` adds a provider (id derived
    from the URL when omitted);
  - `provider add-manual ID --base-url URL …` requires both id and base URL;
  - `provider add-builtin PRESET [--api-key KEY|-] [--api-key-env VAR] [--models a,b]`
    configures a builtin preset with its preset wire/auth/header/env defaults;
  - `provider catalog list` prints the preset catalog; `provider catalog add PRESET …` is the
    catalog alias of `add-builtin`;
  - `provider edit ID` applies any of `--base-url`, `--wire`, `--auth`, `--header`,
    `--api-key KEY|-`, `--clear-api-key` (mutually exclusive with `--api-key`), `--api-key-env`,
    `--models a,b`, `--allow-private-network` / `--no-allow-private-network` (mutually
    exclusive); no flags is an error;
  - `provider remove ID` removes the entry and stored credential (`not_found` error otherwise);
  - `provider auth ID [--api-key KEY|- | --remove]` (mutually exclusive) stores, removes or
    reports the credential (`provider`, `configured`, `has_key`, `api_key_env`). `--api-key -`
    reads one line from stdin so keys stay out of shell history and argv.
- R3. `mcp edit NAME` (`mcp_edit.rs`): changes one server while preserving unrelated fields.
  `--command` switches/keeps a stdio server (optional `--arg`, `--transport stdio`);
  `--url` switches/keeps HTTP/SSE (`--transport http|sse`, default keeps the existing kind);
  `--auth oauth`, `--bearer-env VAR`, `--allow-private-network` adjust remote fields; `--arg`
  without `--command` replaces stdio args. Errors: no flags, `--command` + `--url`, stdio-only
  flags without `--url`, `--arg` on a remote server, unknown server.
- R4. `mcp` keeps `add/list/remove/test/enable/disable`; `provider` and `mcp` validation errors
  exit 1.
- R5. `auth status|login|logout` (`auth_cmd.rs`): `status` prints `region`, `oauth_host`,
  `base_url`, `has_token`, `has_api_key` and whether `managed:omnicode` is configured;
  `login`/`logout` are the same device-flow/API-key login and logout as the top-level commands.
- R6. Top-level session aliases (`session_ops.rs`):
  - `fork ID [--at N]` = `session fork`;
  - `export ID [--debug] [-o PATH] [-y|--yes] [--include-blobs] [--no-include-global-log]
    [--encrypt]` — session ZIP or `--debug` redacted ZIP; `--debug` conflicts with
    `--include-blobs`/`--encrypt`; an existing output file is refused (exit 1) unless `-y`;
  - `import FILE [--force]` auto-detects a ZIP archive (import as a session), a transfer JSON
    (`format = omnicode.session.transfer/1`, import as a new session) or a legacy JSON export;
  - `apply FILE [--target ID] [--force]` merges a transfer document into an existing session
    (default target = the transfer's session id); a ZIP is rejected with a clear message;
  - `import-apply FILE [--target ID] [--force]` applies a transfer document, or imports a ZIP
    as a new session (rejecting `--target` with a ZIP).
- R7. `web` and hidden `daemon` accept `--log-level error|warn|info|debug|trace` (default
  `info`, validated by clap: invalid value exits 2). Output includes `log_level: <level>`;
  `debug`/`trace` also emit `debug: …` startup lines (daemon host/port, bootstrap readiness,
  attach) to stderr; other levels stay silent.
- R8. Future-wave parity commands parse their full argument surface and exit 1 with
  `` `omnicode <cmd>` is not available in this build yet: <feature> is planned for <wave>. ``:
  `rc` (alias `remote`), `acp`, `app`, `install-desktop`, `migrate`, `upgrade` (`-y/--yes`),
  `vis`, `channels`. The hidden `__plugin_run_node` / `__update_download` helpers land with the
  plugin-command/update features that invoke them (no callers exist yet).
- R9. No legacy names; each module stays under the 400-line guard (`cli_commands.rs`,
  `provider_cmd.rs`, `mcp_edit.rs`, `session_ops.rs`, `stub_cmd.rs`); `main.rs` shrinks to the
  parse/dispatch entry.

### 0027b — Root flags, prompt modes, stream-json, json-schema, goals

- R10. Root flags (`cli_commands.rs` + `cli_options.rs`): `-S`, `--session [<ID>]` (bare opens
  the TUI picker; prompt mode requires an id), hidden `-r`/`--resume [<ID>]` alias (conflicts
  with `--session`), `-c`/`--continue`, `-m`/`--model`, `-p`/`--prompt`, `--output-format
  text|stream-json`, `--input-format text|stream-json`, `--json-schema <FILE>`, `-y`/`--yolo`
  (hidden aliases `--yes`, `--auto-approve`), `--auto`, `--plan`, repeatable `--skills-dir
  <DIR>` and `--add-dir <DIR>`, plus the global `--agent`/`--agent-file`. Prompt mode is no
  subcommand with `-p` or `--input-format`. `--help` lists the public flags only; unknown
  `--output-format`/`--input-format` values and missing flag values fail clap with exit 2.
  Conflict/validation errors exit 1 with the parity messages: `Prompt cannot be empty.`,
  `JSON schema path cannot be empty.`, `--json-schema requires prompt mode (-p).`,
  `Cannot combine --input-format with -p.`, `Model cannot be empty.`, `Output format is only
  supported in prompt mode.`, `Cannot combine --prompt with --yolo.` / `--auto.` / `--plan.`,
  `Cannot use --session without an id in prompt mode.`, `Cannot combine --continue,
  --session.`, `Cannot combine --yolo with --auto.`, `Prompt mode cannot be combined with a
  subcommand.`, `--add-dir "<dir>" is not a directory.`. `OMNICODE_MODEL_OUTPUT_FORMAT` sets
  the prompt-mode default output format (flag wins; ignored outside prompt mode; invalid value
  exits 1 with `Invalid OMNICODE_MODEL_OUTPUT_FORMAT value "<v>". Expected one of: text,
  stream-json.`).
- R11. Permission flag meaning keeps the old CLI copy: `-y/--yolo` is Ask When Needed
  (`omnicode_config::PermissionMode::Auto`), `--auto` is Never Ask (`PermissionMode::Yolo`),
  `--plan` starts plan mode. Prompt mode always runs with a transient Never Ask (`yolo`)
  override for that handle only (`SessionHandle::set_permission_transient`,
  `apply_permission_override` in `session.rs`/`session_permissions.rs`), never written to the
  wire log and never overriding durable config for later sessions.
- R12. Prompt-mode session and context options (`prompt.rs`): text comes from `-p` or stdin
  (`--input-format text`; blank input errors `No input received on stdin.`); `--input-format
  stream-json` reads NDJSON lines (bare JSON strings, or objects with `type: "user"|"text"` and
  `text` or `content[].text` parts; other typed objects are ignored; invalid JSON errors
  `Invalid JSON input line: …`, missing text errors `Every stream-json input line must carry
  text.`), joining lines with `\n`. `--session <id>` resumes or exits 1 with `Session "<id>"
  not found.`; `--continue` resumes the latest session whose canonical `work_dir` matches
  `--cwd` (or prints `No sessions to continue under "<cwd>"; starting a fresh session.`);
  otherwise a new session titled `prompt: <first 40 chars>` is created. `--model` overrides
  the model for the run; `--skills-dir` replaces auto-discovered user/project skill roots
  (plugin roots still append) and `--add-dir` merges extra workspace roots into the path
  policy, via `HarnessOptions::{skills_dirs,additional_dirs}` (`skill_roots_with_dirs`,
  `apply_ports`) also used by the TUI (`harness_options()`); `--agent`/`--agent-file` bind a
  profile on new sessions only.
- R13. Output formats (`prompt_output.rs`): `text` prints assistant text blocks (`• ` first
  line, two-space continuation indent, blank line after) to stdout and thinking, tool calls,
  tool results and errors as `• ` transcript blocks to stderr, plus `omnicode version <v>` and
  the resume hint `To resume this session: omnicode -r <session>` on stderr. `stream-json`
  writes NDJSON to stdout: `{"role":"meta","type":"system.version","version":…}`, assistant
  `{"role":"assistant","content":…}` / `{"role":"assistant","tool_calls":[…]}` (thinking
  excluded), tool `{"role":"tool","tool_call_id":…,"content":…}`, goal summary
  `{"type":"goal.summary",…}` and `{"role":"meta","type":"session.resume_hint","session_id":…,
  "command":…,"content":…}`; transcript bullets are omitted from both streams. Goal summaries
  and resume hints are only emitted on successful runs.
- R14. `--json-schema <FILE>` (`json_schema.rs` + `json_schema_tests.rs`): the schema file must
  be a JSON object (read/parse errors exit 1); prompt mode appends a single-JSON-value
  instruction with the schema to the prompt; the final assistant answer is extracted raw or
  from a ```` ```json ```` fence and validated against the supported subset (`type`, `enum`,
  `const`, `properties`, `required`, `additionalProperties`, `items` incl. tuples,
  `minItems`/`maxItems`, `minLength`/`maxLength`, `pattern`, `minimum`/`maximum`/exclusive
  bounds, `allOf`/`anyOf`/`oneOf`/`not`, local `$ref` into `definitions`/`$defs` with a depth
  cap). Failures exit 1 with `Output does not match --json-schema: …` and print no resume hint.
- R15. Headless goals (`parse_headless_goal`, `run_goal`, `goal_exit_code`): `/goal <objective>`
  (or `/goal replace <objective>`) enters goal mode without sending the `/goal` prefix; only
  the objective is sent, an active goal continues with `GOAL_CONTINUATION_PROMPT` up to 32
  continuation turns (then pauses with `goal turn limit reached`), and other `/goal`
  subcommands fall through as normal prompts. Malformed create commands exit 1 before any
  model request. Terminal summary prints `Goal [<status>]: <reason> (turns: N, tokens: M)` to
  stderr or a `goal.summary` NDJSON line (`goalId`, `status`, `reason`, `turnsUsed`,
  `tokensUsed`, `wallClockMs`) before the resume hint. Exit codes: 0 for complete/other, 3
  for blocked, 6 for paused.
- R16. Prompt-mode background tasks follow `[background]` (`print_background_mode`,
  `print_wait_ceiling_ms`, `print_max_turns`, `keep_alive_on_exit`): `exit` returns after the
  turn; `drain` waits until no task is active or the ceiling passes; `steer` prompts a
  follow-up turn with the task notification for each unreported terminal batch, bounded by
  `print_max_turns` and the ceiling. Managers shut down on exit unless `keep_alive_on_exit`.
- R17. Sizes stay under the 400-line guard (`json_schema.rs` split its tests to
  `json_schema_tests.rs`; `session.rs` and TUI `state.rs` moved helpers to
  `session_permissions.rs`/`harness_options.rs`); no legacy names; typed errors.

## Tests

- `apps/cli/tests/cli_flags.rs` (4): `--help` lists public root flags and hides `--resume`/
  `--auto-approve`; conflict/validation matrix exits 1 with the parity messages; clap exits 2
  for unknown formats, missing values and empty `--json-schema`; `OMNICODE_MODEL_OUTPUT_FORMAT`
  handling (prompt-only, invalid value, ignored outside prompt mode); TUI flag parse reaching
  the launch path.
- `apps/cli/tests/prompt_modes.rs` (4): text mode stdout/stderr split with transcript and
  resume hint against a mock SSE provider; stream-json normalized NDJSON snapshot
  (version, tool_calls, tool, assistant, resume hint; thinking excluded); stdin text and
  stream-json input formats with malformed/no-text/empty errors; json-schema accept, fenced
  JSON, non-JSON and type mismatch failures plus invalid schema file.
- `apps/cli/tests/prompt_flags_goals.rs` (4): model override, `--session` resume,
  `--continue` and missing-session error; `--skills-dir` replaces user roots; `--add-dir`
  directory validation and run reachability; headless goals (complete exit 0, blocked exit 3,
  continuation turn, stream-json `goal.summary` before resume hint, malformed `/goal replace`).
- `apps/cli/tests/common/mod.rs`: scripted mock OpenAI-compatible SSE provider (records
  request bodies) + config/CLI runner shared by the prompt-mode suites.
- `apps/cli/tests/provider_cli.rs` (3): catalog list + `add-builtin`/`catalog add` with stored
  key + 0600 credentials + JSON/table list; `add-manual`/`add` id derivation/edit/auth
  status + stdin key + remove/remove round trip; validation and conflict exit codes (missing
  base URL, bad URL/wire, unknown preset/provider, no-change edit, clap conflicts exit 2).
- `apps/cli/tests/subcommands_cli.rs` (5): help surface lists every parity command and flag;
  future stubs exit 1 with the unavailable message (including the `remote` alias and
  `upgrade -y`); `auth status` → `auth login --api-key` → `auth logout` → `status`;
  `mcp edit` stdio args, stdio→HTTP (OAuth + bearer + private) → SSE → stdio round trip with
  saved JSON field assertions and validation matrix; `web --log-level` help, invalid value
  exit 2 and debug/quiet stderr.
- `apps/cli/tests/session_ops_cli.rs` (2): `fork` + `export` (zip/debug, overwrite refusal and
  `-y`, `--debug` conflicts) + `import` zip conflict/`--force`/fresh home; transfer export,
  `apply --target`, `import-apply` (transfer + zip, `--target` rejection), `import` transfer
  conflict/`--force`, legacy JSON import.
- Existing CLI suites (`agent_flags`, `auth_login`, `daemon_cli`, `mcp_cli`,
  `print_background`, `prompt_surface`, `session_compact`, plus the `omnicode` bin unit tests)
  stay green; CLI package now has 38 tests (5 bin unit + 33 integration across 13 suites).
