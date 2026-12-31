---
title: CLI reference
description: Every omnicode subcommand, flag and environment override.
---

# CLI reference

```
omnicode [GLOBAL OPTIONS] [COMMAND]
```

With no command, `omnicode` opens the interactive terminal UI.

## Global options

| Option | Meaning |
| --- | --- |
| `--home <DIR>` | Override the OmniCode home (default `~/.omnicode` or `OMNICODE_HOME`) |
| `--cwd <DIR>` | Working directory for the TUI (default: current directory) |
| `-r`, `--resume [<ID>]` | Resume a session; bare opens the picker. Aliases `-S`, `--session` (before a subcommand) |
| `-c`, `--continue` | Continue the most recent session for the working directory |
| `--agent <PROFILE>` | Main-agent profile for a new session (conflicts with `--session`/`--continue`) |
| `--agent-file <FILE>` | Agent Markdown file for a new session (conflicts with `--agent`/`--session`/`--continue`) |
| `-h`, `--help` | Print help |
| `-V`, `--version` | Print version |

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

### `web`

`omnicode web [--host <HOST>] [--port <PORT>] [--no-open]` starts the local daemon (or attaches to
the running instance for the same `--home`) and opens the browser at the bootstrap URL
`http://<host>:<port>/#token=<token>`. When attaching, the token is read from
`<home>/daemon.token`; the URL fragment is exchanged once for an HttpOnly session cookie.
`--no-open` (or `OMNICODE_NO_BROWSER=1`) only prints the URLs. When this command starts the daemon
it runs in the foreground until SIGINT/SIGTERM; when attaching it returns after opening the browser.

### `daemon` (hidden)

`omnicode daemon [--host <HOST>] [--port <PORT>]` runs the local daemon in the foreground without
opening a browser. It serves the same API on `<home>/daemon.sock` (0600) and the loopback listener
(ephemeral port by default), prints `http`, `socket` and `token_file`, and shuts down cleanly on
SIGINT/SIGTERM or `POST /api/v1/shutdown` (admin grant). Only one daemon may run per home.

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

### `tools list`

Lists the builtin tool catalog (name, read-only flag, description).

### `skills`

| Subcommand | Description |
| --- | --- |
| `list [--cwd <DIR>]` | List discovered skills with source, trust and path |
| `prompt [--cwd <DIR>] [--budget N]` | Print the prompt catalog block (default budget 6000) |

### `mcp`

| Subcommand | Description |
| --- | --- |
| `list` | List configured MCP servers (`name`, transport, enabled/disabled, auth, target) |
| `add <NAME> --command <CMD> [--arg <A>]...` | Add a stdio MCP server |
| `add <NAME> --url <URL> [--transport http\|sse] [--auth oauth] [--bearer-env <VAR>] [--allow-private-network]` | Add a remote HTTP/SSE MCP server |
| `remove <NAME>` | Remove a server |
| `test <NAME>` | Connect, list tools and ping; reports tool count and OAuth state |
| `enable <NAME>` / `disable <NAME>` | Toggle a server |

All commands read and write `<home>/mcp.json`; validation errors and missing servers exit 1.

### `sdk`

| Subcommand | Description |
| --- | --- |
| `schema [--out <DIR>] [--check]` | Write the JSON Schema + TypeScript contract (default `specs/sdk`) or check drift |
| `serve` | Serve SDK JSON-RPC 2.0 over stdio until EOF |

### `prompt <TEXT>`

Run one headless prompt turn against the configured provider.

| Option | Meaning |
| --- | --- |
| `--model <ALIAS>` | Model alias (`provider/model`); defaults to `config.toml` |
| `--session <ID>` | Continue an existing session |
| `--agent` / `--agent-file` | Bind a main-agent profile for a new session |

In print mode, `[background]` controls whether the command exits, drains or steers background
tasks after the turn (`print_background_mode`, `print_wait_ceiling_s`, `print_max_turns`).

## Environment

`OMNICODE_HOME` sets the home directory when `--home` is absent. See
[Environment variables](environment.md) for the full list.
