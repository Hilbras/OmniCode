# 0027 — CLI parity (0027a: subcommands; 0027b: flags and prompt modes)

Status: **0027a implemented 2027-01-01** (`apps/cli` command surface). 0027b (main flags,
prompt modes, stream-json, json-schema, goal exit codes, print background) extends this file.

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

## Tests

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
  `print_background`, `prompt_surface`, `session_compact`) stay green (23 CLI tests total).
