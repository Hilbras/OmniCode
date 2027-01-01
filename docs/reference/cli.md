---
title: CLI reference
description: Every omnicode subcommand, flag and environment override.
---

# CLI reference

```
omnicode [GLOBAL OPTIONS] [COMMAND]
```

With no command, `omnicode` opens the interactive terminal UI, or runs prompt mode when `-p` or
`--input-format` is given.

## Root options

| Option | Meaning |
| --- | --- |
| `--home <DIR>` | Override the OmniCode home (default `~/.omnicode` or `OMNICODE_HOME`) |
| `--cwd <DIR>` | Working directory for the TUI / prompt-mode run (default: current directory) |
| `-S`, `--session [<ID>]` | Resume a session by id; bare opens the session picker in the TUI. In prompt mode an id is required. Hidden old alias: `-r`, `--resume` (conflicts with `--session`) |
| `-c`, `--continue` | Continue the most recent session for the working directory (conflicts with `--session`) |
| `-m`, `--model <ALIAS>` | Model alias (`provider/model`) for this invocation; defaults to `config.toml` |
| `-p`, `--prompt <TEXT>` | Run one prompt non-interactively (prompt mode) and exit |
| `--output-format text\|stream-json` | Prompt-mode output format (default `text`; flag wins over `OMNICODE_MODEL_OUTPUT_FORMAT`) |
| `--input-format text\|stream-json` | Read the prompt from stdin as text or newline-delimited JSON |
| `--json-schema <FILE>` | Require the final answer to validate against a JSON Schema file (prompt mode only) |
| `-y`, `--yolo` | Start in Ask When Needed mode: routine edits/commands run automatically; risky actions, questions and plans still ask. Hidden aliases: `--yes`, `--auto-approve` |
| `--auto` | Start in Never Ask mode: never interrupts you (conflicts with `--yolo`) |
| `--plan` | Start in plan mode |
| `--skills-dir <DIR>` | Load skills from this directory instead of auto-discovered user/project roots (repeatable) |
| `--add-dir <DIR>` | Add an extra workspace directory for this session (repeatable; must be a directory) |
| `--agent <PROFILE>` | Main-agent profile for a new session (global; conflicts with `--session`/`--continue`) |
| `--agent-file <FILE>` | Agent Markdown file for a new session (global; conflicts with `--agent`/`--session`/`--continue`) |
| `-h`, `--help` | Print help |
| `-V`, `--version` | Print version |

Permission flag naming follows the legacy CLI: `-y/--yolo` means **Ask When Needed**
(internal `PermissionMode::Auto`) and `--auto` means **Never Ask** (internal
`PermissionMode::Yolo`). `--yolo`, `--auto` and `--plan` are rejected together with `-p`
(prompt mode runs with a transient Never Ask policy for that run only and never writes a
permission note to the session log).

### Prompt mode

`omnicode -p "Explain this repository"` runs a single non-interactive prompt (or a headless
goal, see below) and exits. The older `omnicode prompt <TEXT>` subcommand remains as a
text-mode alias.

- Input: `-p <TEXT>`, or `--input-format text` to read stdin, or `--input-format
  stream-json` to read NDJSON lines (bare JSON strings or `{"type":"user"|"text","text":…}` /
  `content` text-part objects; other typed objects are ignored and empty input errors).
- Session: `--session <ID>` resumes (missing id → exit 1), `--continue` resumes the latest
  session whose working directory matches `--cwd` (otherwise a notice and a fresh session), and
  the default creates a new session titled `prompt: <first 40 chars>`. `--model` overrides the
  model for the run; `--skills-dir` replaces the auto-discovered user/project skill roots
  (plugin roots still apply); `--add-dir` merges extra workspace roots into the path policy;
  `--agent`/`--agent-file` bind a profile on new sessions only.
- Text output (default): assistant answers print to **stdout** as `• ` blocks (continuation
  lines indented two spaces, blank line after); thinking, tool calls, tool results/errors,
  `omnicode version <v>` and the resume hint print to **stderr**. Tool output never lands on
  stdout.
- `--output-format stream-json`: NDJSON on stdout, no transcript bullets: `system.version`
  meta line (`role:"meta"`), assistant lines (`role:"assistant"` with `content` and/or
  OpenAI-style `tool_calls`, thinking excluded), tool lines (`role:"tool"`, `tool_call_id`,
  `content`), an optional `goal.summary` line and a final `session.resume_hint` meta line
  (`role:"meta"`, `session_id`, `command`, `content`). Resume hints and goal summaries are
  emitted only on success.
- `--json-schema <FILE>`: the schema must be a JSON object; the model is instructed to answer
  with a single JSON value matching it, the final answer (raw or inside a ```` ```json ````
  fence) is validated locally (types, `enum`/`const`, `properties`/`required`/
  `additionalProperties`, `items`, string/number/array bounds, `pattern`, `allOf`/`anyOf`/
  `oneOf`/`not`, local `$ref`) and a mismatch exits 1 with `Output does not match
  --json-schema: …` and no resume hint.
- Headless goals: `-p "/goal <objective>"` (or `/goal replace <objective>`) creates a goal and
  sends only the objective; while the goal stays active the CLI continues with the goal
  continuation prompt (at most 32 continuation turns, then pauses). The terminal summary is
  `Goal [<status>]: <reason> (turns: N, tokens: M)` on stderr, or a `goal.summary` NDJSON line
  (`goalId`, `status`, `reason`, `turnsUsed`, `tokensUsed`, `wallClockMs`). Exit codes: **0**
  complete/other, **3** blocked, **6** paused. Malformed `/goal` create commands exit 1 before
  any model request; other `/goal` subcommands run as ordinary prompts.
- Background tasks after the turn follow `[background]`: `print_background_mode = "exit"`
  returns immediately, `"drain"` waits for active tasks (bounded by `print_wait_ceiling_ms`),
  and `"steer"` runs follow-up turns with task notifications (bounded by `print_max_turns`
  and the ceiling). `keep_alive_on_exit` controls whether task processes are left running.
- Validation failures (empty prompt/model, conflicting flags, missing schema file, non-directory
  `--add-dir`, bad `OMNICODE_MODEL_OUTPUT_FORMAT`) print `error: …` and exit 1; unknown
  `--output-format`/`--input-format` values fail clap with exit 2.

## Commands

### `version`

Prints the OmniCode version, protocol version and wire version.

### `doctor`

Checks the local environment and store health: home path, session count, FTS5 availability,
indexed event count and the resolved config summary.

### `login`

`omnicode login [--region mainland-cn|global] [--api-key KEY]` authenticates with the managed
OmniCode account. Without `--api-key` it runs the OAuth device-code flow: the verification URL
and user code are printed to stderr, then the CLI polls until approval. `Ctrl-C` cancels the
login (exit 1). On success the token is stored under `<home>/credentials/omnicode.json` (mode
0600) and `[providers."managed:omnicode"]` is written to `config.toml` as the default provider.
`--api-key` stores a platform API key in `credentials.json` instead. `--region` selects the
`mainland-cn` (omnicode.com) or `global` (omnicode.ai) endpoints; `OMNICODE_OAUTH_HOST`,
`OMNICODE_AUTH_HOST` and `OMNICODE_BASE_URL` override the hosts.

### `logout`

Removes the managed OAuth token, platform API key, `managed:omnicode` provider entry and resets
the default model provider when it pointed at the managed account.

### `auth`

`omnicode auth status|login|logout` is the managed-account family: `status` prints `region`,
`oauth_host`, `base_url`, `has_token`, `has_api_key` and whether `managed:omnicode` is configured
in `config.toml`; `login` and `logout` behave exactly like the top-level commands above.

### `web`

`omnicode web [--host <HOST>] [--port <PORT>] [--no-open] [--log-level LEVEL]` starts the local
daemon (or attaches to the running instance for the same `--home`) and opens the browser at the
bootstrap URL `http://<host>:<port>/#token=<token>`. When attaching, the token is read from
`<home>/daemon.token`; the URL fragment is exchanged once for an HttpOnly session cookie.
`--no-open` (or `OMNICODE_NO_BROWSER=1`) only prints the URLs. When this command starts the daemon
it runs in the foreground until SIGINT/SIGTERM; when attaching it returns after opening the browser.
`--log-level` is one of `error`, `warn`, `info` (default), `debug` or `trace` (invalid values fail
clap parsing with exit 2); the output includes `log_level: <LEVEL>` and `debug`/`trace` also print
`debug: …` startup lines to stderr.

### `daemon` (hidden)

`omnicode daemon [--host <HOST>] [--port <PORT>] [--log-level LEVEL]` runs the local daemon in the
foreground without opening a browser. It serves the same API on `<home>/daemon.sock` (0600) and the
loopback listener (ephemeral port by default), prints `log_level`, `http`, `socket` and
`token_file`, and shuts down cleanly on SIGINT/SIGTERM or `POST /api/v1/shutdown` (admin grant).
Only one daemon may run per home.

`omnicode daemon schema [--out <DIR>] [--check]` regenerates the daemon contract files
(`specs/daemon/openapi.json`, `asyncapi.json`, `client.ts`, `client-http.ts`) from the Rust
types; with `--check` it only verifies the committed files are current and exits non-zero
naming stale ones. Run it after changing any route, frame or model type.

### `session`

| Subcommand | Description |
| --- | --- |
| `create [--title <TITLE>]` | Create a new session |
| `list` | List sessions (`id`, `updated_at`, `title`) |
| `show <ID>` | Show metadata and projected state |
| `replay <ID> [--upto N]` | Replay a session's wire log |
| `search <QUERY> [--limit N] [--offset N] [--session ID] [--project PATH] [--kind user\|assistant\|tool] [--since TIME] [--until TIME]` | Search session transcripts (prompts, assistant replies, bounded tool outputs) with snippets and pagination; notes incomplete results on stderr |
| `rename <ID> <TITLE>` | Rename a session |
| `fork <ID> [--at N]` | Fork a session |
| `undo <ID>` | Undo the last turn |
| `export <ID>` | Export a session as JSON |
| `import <FILE>` | Import a session from JSON |
| `export-zip <ID> [-o PATH] [--include-blobs] [--no-include-global-log] [--encrypt]` | Export a ZIP archive with hash manifest (optional history blobs/global log; `--encrypt` uses `OMNICODE_EXPORT_PASSWORD`) |
| `export-debug <ID> [-o PATH] [--no-include-global-log]` | Export a redacted debug ZIP (config, logs, environment summary) |
| `import-zip <FILE> [--force]` | Import a session ZIP archive (encrypted archives read `OMNICODE_EXPORT_PASSWORD`; existing session ids conflict unless `--force`) |
| `transfer-export <ID> [-o PATH] [--sanitize]` | Export a portable transfer document (JSON; `--sanitize` redacts secrets) |
| `transfer-import <FILE> [--target ID] [--apply] [--force]` | Import a transfer as a new session, or `--apply`/merge into an existing session (typed conflicts on differing message seqs) |
| `revert <ID> [--turn N] [--no-files] [--force]` | Revert to the last plan boundary (or explicit turn): snapshot, restore files (unless `--no-files`), emit files diff, append undo markers |
| `rebuild-index` | Rebuild the SQLite index from wire logs |
| `compact <id> [here N] [--preview] [--aggressive] [focus]` | Manual context compaction using the shared `/compact` parser |

### `fork`, `export`, `import`, `apply`, `import-apply`

Top-level shortcuts over the session archive/transfer code (spec 0027a):

| Command | Description |
| --- | --- |
| `fork <ID> [--at N]` | Fork a session (same as `session fork`) |
| `export <ID> [--debug] [-o PATH] [-y\|--yes] [--include-blobs] [--no-include-global-log] [--encrypt]` | Export a session ZIP archive, or the redacted debug ZIP with `--debug`. `--debug` conflicts with `--include-blobs`/`--encrypt`; an existing output file is refused unless `-y` |
| `import <FILE> [--force]` | Auto-detect a ZIP archive (import as a session), a session transfer document (`omnicode.session.transfer/1`, import as a new session) or a legacy JSON export |
| `apply <FILE> [--target ID] [--force]` | Merge a transfer document into an existing session (default target: the transfer's session id); a ZIP is rejected |
| `import-apply <FILE> [--target ID] [--force]` | Apply a transfer document, or import a ZIP archive as a new session (`--target` is rejected with a ZIP) |

### `tools list`

Lists the builtin tool catalog (name, read-only flag, description).

### `skills`

| Subcommand | Description |
| --- | --- |
| `list [--cwd <DIR>]` | List discovered skills with source, trust and path |
| `prompt [--cwd <DIR>] [--budget N]` | Print the prompt catalog block (default budget 6000) |

### `provider`

Providers live in `[providers.<id>]` in `config.toml`; API keys are stored only in the 0600
`<home>/credentials.json` credential store. All subcommands go through the same daemon provider
services the HTTP API and TUI use, so validation and precedence agree everywhere.

| Subcommand | Description |
| --- | --- |
| `list [--json]` | List vendor presets and configured providers (`id`, configured/preset, key/no-key, wire, auth, models, label, base URL); `--json` prints the full response |
| `add [ID] --base-url <URL> [--wire …] [--auth …] [--header …] [--api-key KEY\|-] [--api-key-env VAR] [--models a,b] [--allow-private-network]` | Add a provider with an explicit endpoint (id derived from the URL when omitted) |
| `add-manual <ID> --base-url <URL> [flags]` | Add a custom provider with required id and base URL |
| `add-builtin <PRESET> [--api-key KEY\|-] [--api-key-env VAR] [--models a,b]` | Configure a builtin vendor preset (preset wire/auth/header/env defaults) |
| `catalog list` | List the builtin vendor presets |
| `catalog add <PRESET> [flags]` | Catalog alias of `add-builtin` |
| `edit <ID> [--base-url …] [--wire …] [--auth …] [--header …] [--api-key KEY\|- \| --clear-api-key] [--api-key-env VAR] [--models a,b] [--allow-private-network \| --no-allow-private-network]` | Change fields of a configured provider (or materialize a preset); at least one field is required |
| `remove <ID>` | Remove the entry and its stored credential |
| `auth <ID> [--api-key KEY\|- \| --remove]` | Store, remove or report the API key credential (`provider`, `configured`, `has_key`, `api_key_env`) |

`--api-key -` reads a single line from stdin so the key does not appear in shell history or
process arguments. Mutually exclusive flags (`--api-key` with `--clear-api-key`/`--remove`,
`--allow-private-network` with `--no-allow-private-network`) are rejected by clap with exit 2;
validation failures and unknown providers exit 1.

### `mcp`

| Subcommand | Description |
| --- | --- |
| `list` | List configured MCP servers (`name`, transport, enabled/disabled, auth, target) |
| `add <NAME> --command <CMD> [--arg <A>]...` | Add a stdio MCP server |
| `add <NAME> --url <URL> [--transport http\|sse] [--auth oauth] [--bearer-env <VAR>] [--allow-private-network]` | Add a remote HTTP/SSE MCP server |
| `edit <NAME> [--command <CMD>] [--arg <A>]... [--url <URL>] [--transport http\|sse] [--auth oauth] [--bearer-env <VAR>] [--allow-private-network]` | Change one server while preserving unrelated fields; `--command` switches to stdio, `--url` switches to HTTP/SSE |
| `remove <NAME>` | Remove a server |
| `test <NAME>` | Connect, list tools and ping; reports tool count and OAuth state |
| `enable <NAME>` / `disable <NAME>` | Toggle a server |

All commands read and write `<home>/mcp.json`; validation errors and missing servers exit 1.

### Planned commands

`rc` (alias `remote`), `acp`, `app`, `install-desktop`, `migrate`, `upgrade`, `vis` and `channels`
resolve their flags but report that their feature is not available in this build yet (exit 1:
`` `omnicode <cmd>` is not available in this build yet: … is planned for <wave> ``). They land
with the corresponding Wave 4 features (remote tunnel, ACP host, desktop app and installer,
migration, self-update, inspector, notification channels).

### `sdk`

| Subcommand | Description |
| --- | --- |
| `schema [--out <DIR>] [--check]` | Write the JSON Schema + TypeScript contract (default `specs/sdk`) or check drift |
| `serve` | Serve SDK JSON-RPC 2.0 over stdio until EOF |

### `prompt <TEXT>`

Text-mode alias of `omnicode -p`: runs one headless prompt turn against the configured
provider, prints the assistant answer and transcript, and exits.

| Option | Meaning |
| --- | --- |
| `--model <ALIAS>` | Model alias (`provider/model`); defaults to `config.toml` |
| `--session <ID>` | Continue an existing session |
| `--agent` / `--agent-file` | Bind a main-agent profile for a new session |

Root flags such as `--skills-dir`, `--add-dir`, `--model` and `--agent` also apply. For
stream-json output, JSON Schema validation, stdin input and headless goals use `omnicode -p`.

In print mode, `[background]` controls whether the command exits, drains or steers background
tasks after the turn (`print_background_mode`, `print_wait_ceiling_ms`, `print_max_turns`).

## Environment

`OMNICODE_HOME` sets the home directory when `--home` is absent; `OMNICODE_MODEL_OUTPUT_FORMAT`
sets the prompt-mode output format (`text` or `stream-json`). See
[Environment variables](environment.md) for the full list.
