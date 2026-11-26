# `omnicode` Command

> **Status:** current · **Last reviewed:** 2026-11-26 · **Audience:** OmniCode users, operators, and contributors  
> English is the canonical source. Start at the [manual index](../index.md); see also the [feature inventory](../../../FEATURES.md) and [roadmap](../../../ROADMAP.md).

`omnicode` is the main command for Omnicode CLI, used to start an interactive session in the terminal. Running it without any arguments opens a new session in the current working directory; combined with different flags, you can resume a previous session, skip approvals, start in Plan mode, or load Skills from a custom directory.

```sh
omnicode [options]
omnicode <subcommand> [options]
```

## Main Command Options

All flags are optional — run `omnicode` directly to enter an interactive session:

| Option | Short | Description |
| --- | --- | --- |
| `--version` | `-V` | Print the version number and exit |
| `--help` | `-h` | Show help information and exit |
| `--session [id]` | `-S` | Resume a session. With an ID, opens that session directly; without an ID, enters an interactive selector |
| `--continue` | `-c` | Continue the most recent session in the current working directory, without specifying an ID manually |
| `--model <model>` | `-m` | Specify a model alias for this launch. When omitted, new sessions use `default_model` from the config file |
| `--prompt <prompt>` | `-p` | Run a single prompt non-interactively and stream the Assistant output to stdout. This mode does not open the TUI |
| `--output-format <format>` | | Set the non-interactive output format; supports `text` and `stream-json`. Requires prompt mode (`--prompt` or `--input-format`); defaults to `text` |
| `--input-format <format>` | | Read the prompt from stdin: `text`, or `stream-json` newline-delimited objects with `text` or `content` parts. Implies prompt mode and cannot be combined with `--prompt` |
| `--json-schema <path>` | | Validate the final answer against a JSON Schema file. Requires prompt mode; a non-JSON or non-conforming answer exits non-zero |
| `--yolo` | `-y` | Start in Ask When Needed mode: routine edits and commands run automatically; risky actions, questions, and plans still ask |
| `--auto` | | Start in Never Ask mode: never interrupts you; everything runs and is decided automatically |
| `--plan` | | Start a new session in Plan mode — the AI will prioritize read-only tools for exploration and planning |
| `--skills-dir <dir>` | | Load Skills from the specified directory, replacing the automatically discovered user and project directories. Can be repeated |
| `--agent <name>` | | Start a new session with the specified agent as the main Agent. Cannot be combined with `--session`/`--continue` |
| `--agent-file <path>` | | Load a custom agent from a Markdown file for the new session and select it. Cannot be repeated or combined with `--agent`, `--session`, or `--continue` |
| `--add-dir <dir>` | | Add an extra workspace directory for this session. Relative paths resolve against the current working directory. Can be repeated |

`-r` / `--resume` is a hidden alias for `--session`; `--yes` and `--auto-approve` are hidden aliases for `--yolo` and are not shown in help output.

::: warning
`--yolo` skips human approval for regular tool calls, including file writes and shell command execution. Use it only in trusted working directories. Plan mode exit approval is not bypassed by `--yolo`; `Bash` inside Plan mode is handled under the regular allow rules.
:::

### Flag Conflict Rules

The following combinations are rejected at startup:

- `--continue` and `--session` are mutually exclusive — both mean "resume a previous session"
- `--yolo` and `--auto` are mutually exclusive — the two permission modes cannot be combined
- `--prompt` cannot be used with `--yolo`, `--auto`, or `--plan` — non-interactive mode uses `auto` permission by default
- `--output-format` requires prompt mode (`--prompt` or `--input-format`)
- `--input-format` cannot be combined with `--prompt` — the prompt already comes from stdin
- `--json-schema` requires prompt mode

When resuming a session, you can override its saved permission or plan mode by adding `--auto`, `--yolo`, or `--plan`. For example, `omnicode --continue --auto` resumes the latest session and switches it to Never Ask mode.

## Common Usage

Start a new session directly:

```sh
omnicode
```

Pick up where you left off (automatically finds the most recent session in the current directory):

```sh
omnicode --continue
```

Choose from the session history list, or specify a known ID directly:

```sh
omnicode --session
omnicode --session 01HZ...XYZ
```

Skip approval prompts — suitable for batch tasks that are known to be safe:

```sh
omnicode --yolo
```

Let the Agent handle everything autonomously, without asking the user questions:

```sh
omnicode --auto
```

Read the code and produce an implementation plan before making any file changes:

```sh
omnicode --plan
```

### Custom Skills Directories

There are two ways to specify Skills directories, with different semantics:

- **`--skills-dir <dir>`** (CLI flag): **Replaces** the automatically discovered user and project directories for this launch only. Can be repeated to stack multiple directories:

  ```sh
  omnicode --skills-dir /path/to/team-skills --skills-dir ./local-skills
  ```

- **`extra_skill_dirs`** (`config.toml`): **Adds** directories on top of the automatically discovered ones, taking effect permanently. Suitable for configuring team-shared Skills. See [Agent Skills](../customization/skills.md).

### Custom Agents

`--agent` and `--agent-file` select which agent drives a new session, in both print mode (`omnicode -p`) and the interactive TUI:

```sh
omnicode --agent reviewer
omnicode -p --agent reviewer "Review the changes on this branch"
```

`--agent-file` registers a single agent file at the highest priority for this launch only and selects it; the flag cannot be repeated, and `--agent` and `--agent-file` are mutually exclusive. Both flags only apply when starting a new session — neither can be combined with `--session`/`--continue`, because the agent is bound at session creation and resuming restores the bound agent automatically. The selection is fixed at the session's first bind and cannot be switched later; in the TUI the flags bind only the startup session, and a session created later in the same process (for example via `/new`) starts with the default agent. See [Agents and Sub-Agents](../customization/agents.md#custom-agents) for the agent file format and discovery directories.

## Non-Interactive Execution

When running a single prompt in a script or CI environment, use `-p`:

```sh
omnicode -p "Summarize the current repository status"
```

Output uses a transcript style: thinking content and Assistant text are both prefixed with `• `, and wrapped lines are indented by two spaces. Assistant text goes to stdout; thinking, tool progress, and "resuming session" notices go to stderr. In `-p` mode, no human approval is requested — regular tool calls are handled under the `auto` permission policy, while static deny rules remain in effect.

Temporarily switch the model:

```sh
omnicode -m omnicode/omnicode-for-coding -p "Explain the latest diff"
```

When you need to parse output programmatically, use the `stream-json` format — each line on stdout is a JSON object:

```sh
omnicode -p "List changed files" --output-format stream-json
```

Read the prompt from stdin, and validate the answer against a schema:

```sh
printf '%s\n' '{"type":"user","text":"Reply with exactly: ok"}' \
  | omnicode --input-format stream-json

omnicode -p "Extract the name from: my name is Hassan." --json-schema name.schema.json
```

In `stream-json` mode, regular replies produce an Assistant message; when the model calls a tool, an Assistant message with `tool_calls` is emitted first, followed by the corresponding Tool message, then subsequent Assistant messages. Thinking content is not written to JSONL; tool progress and "resuming session" notices are still written to stderr.

## Subcommands

`omnicode` provides the following subcommands: `login` (non-interactive login), `acp` (ACP IDE mode), `web` (run the local REST/WebSocket/web service in the foreground and open the web UI), `doctor` (validate configuration files), `export` (export a session), `migrate` (migrate legacy data), `upgrade` (check for updates), `provider` (manage providers), and `auth` (check and manage provider credentials).

### `omnicode login`

Log in to Omnicode OAuth via the RFC 8628 device-code flow, without entering the TUI. The command issues a device authorization request, prints the verification URL and user code to stderr, then polls until the browser-side authorization is complete. The generated token is written to the same local location as TUI `/login` and is loaded automatically the next time `omnicode` starts.

```sh
omnicode login
```

This subcommand has no flags. Press `Ctrl-C` at any time during polling to cancel; the exit code is `1` on cancellation or failure, and `0` on success.

### `omnicode acp`

Switch Omnicode CLI to ACP (Agent Client Protocol) mode, communicating with an IDE via JSON-RPC over stdin/stdout so the editor can directly drive omnicode's sessions and tool calls. You typically do not need to run this manually — the IDE starts it as a subprocess entry point. For configuration, see [Using in IDEs](../guides/ides.md); for technical details, see the [omnicode acp reference](./omnicode-acp.md).

```sh
omnicode acp
```

### `omnicode web`

Run the local Omnicode server in the foreground of the current terminal — a single process that exposes the REST + WebSocket API and serves the web UI from the same origin — and open the web UI in the default browser once it is ready. The command stays attached to the terminal and shuts down cleanly on `SIGINT` / `SIGTERM` (e.g. `Ctrl-C`).

When the server is running, `GET /openapi.json` returns the REST OpenAPI document and `GET /asyncapi.json` returns the local WebSocket AsyncAPI document. For an end-to-end walkthrough of driving sessions over the API, see [Server API: Drive a session over the API](./server-api.md#drive-a-session-over-the-api); for the protocol details, see the [Server API](./server-api.md) reference.

```sh
omnicode web                 # run the server in the foreground and open the browser
omnicode web --no-open       # don't open the browser
omnicode web --port 58628    # pick a specific bind port
```

Multiple instances can share one home directory: each registers itself under `~/.omnicode/server/instances/`, and a busy port is retried with `port + 1` (58628, 58629, …).

| Option | Description |
| --- | --- |
| `--port <port>` | Bind port; defaults to `58627`; a busy port is retried with `+1` |
| `--host [host]` | Bind host; omit for `127.0.0.1` (this machine only), pass a bare `--host` for `0.0.0.0` (all interfaces) |
| `--allowed-host <host...>` | Extra Host header values allowed through the DNS-rebinding check; repeatable or comma-separated |
| `--log-level <level>` | Enable server logs at the selected level; omitted by default |
| `--debug-endpoints` | Mount `/api/v1/debug/*` routes (off by default) |
| `--dangerous-bypass-auth` | Disable bearer-token auth on all REST and WebSocket routes so the web UI connects without a token; only for trusted networks or behind an authenticating proxy |
| `--web-title <title>` | Custom browser tab title for the web UI; defaults to the workspace directory name |
| `--no-open` | Do not open the browser once the server is ready |

`omnicode web` binds to local loopback only by default and prints the bearer token in the startup banner; the web UI authenticates automatically via the `#token=` URL fragment.

::: info
The `omnicode server` command tree is deprecated: any `omnicode server …` invocation (including all legacy subcommands) only prints a deprecation notice and exits with code 1 — use `omnicode web` instead. The one exception is `omnicode server kill`, which stays functional for stopping servers started by a version before 0.28.0. The notice will be removed in the next major version of Omnicode.
:::

::: danger
`--dangerous-bypass-auth` disables authentication entirely. Anyone who can reach the port gets full access to your sessions, filesystem, and shell. Only use it on a trusted network or behind your own authenticating reverse proxy, and stop the server with `Ctrl+C` when you are done.
:::

#### `omnicode server kill`

Deprecated — only stops a server started by a version before 0.28.0. Those versions could leave a background server behind, recorded in the legacy single-instance lock at `~/.omnicode/server/lock`; the command first tries `POST /api/v1/shutdown` for a graceful exit, then signals the recorded pid with SIGTERM, escalating to SIGKILL when needed, and removes the lock file once the process is confirmed dead. Servers started by `omnicode web` run in the foreground — stop them with `Ctrl+C` instead.

#### `omnicode web rotate-token`

Generate a new persistent bearer token (written to `~/.omnicode/server.token`); the previous token stops working immediately. The token is shared by the whole home directory, so every running instance picks the new one up on its next auth check — no restart needed.

### `omnicode app`

Open Omnicode desktop and start a new chat in the current directory or a specified directory:

```sh
omnicode app
omnicode app ~/project
```

This requires an installed desktop version that supports opening workspaces from the CLI. Relative paths are resolved from the current directory. An existing workspace opens a new draft instead of restoring its previous session.

If the system reports that it cannot open the app, the command suggests `omnicode install-desktop`, which opens the download page. This command does not download or install the desktop app automatically.

### `omnicode install-desktop`

Print the Omnicode desktop app page and open it in the default browser, so you can download and install the desktop app without leaving the terminal. The URL follows the active region: `https://www.omnicode.com/code` on the mainland region, `https://www.omnicode.ai/code` on the global region.

```sh
omnicode install-desktop
```

This subcommand has no flags. The former name, `omnicode install-app`, still works as a hidden alias. The same page is also reachable from the TUI with the `/desktop` (alias `/install-desktop`) slash command.

### `omnicode doctor`

Validate `config.toml` and `tui.toml` without starting the TUI or modifying either file. By default, the command checks the files under `OMNICODE_HOME` (or `~/.omnicode` when the environment variable is unset). Missing default files are reported as skipped because built-in defaults can apply.

```sh
omnicode doctor
```

| Command | Description |
| --- | --- |
| `omnicode doctor` | Validate the default `config.toml` and `tui.toml` |
| `omnicode doctor config [path]` | Validate only `config.toml`, using `path` instead of the default file when provided |
| `omnicode doctor tui [path]` | Validate only `tui.toml`, using `path` instead of the default file when provided |

When an explicit path is passed, the file must exist. The command exits with `0` when all checked files are valid or skipped, and `1` when any requested file is missing or invalid.

```sh
# Check the default config files
omnicode doctor

# Check only the default runtime config
omnicode doctor config

# Check a candidate TUI config before replacing the live config
omnicode doctor tui ./tui.toml
```

### `omnicode export`

Package a session into a ZIP file for sharing, archiving, or submitting bug reports.

```sh
omnicode export [sessionId] [options]
```

| Parameter / Option | Short | Description |
| --- | --- | --- |
| `sessionId` | | The ID of the session to export. When omitted, the most recent session in the current working directory is automatically selected and requires confirmation |
| `--output <path>` | `-o` | Output ZIP file path. When omitted, writes to a default filename in the current directory |
| `--yes` | `-y` | Skip the confirmation prompt for the default session and export directly |
| `--no-include-global-log` | | Do not include the global diagnostic log. Included by default |

The export contains all files in the target session directory. The global diagnostic log (`~/.omnicode/logs/omnicode.log`) is included by default because it may contain events from other sessions or projects; add `--no-include-global-log` if you do not want to share it.

```sh
# Export the most recent session in the current directory, skipping confirmation
omnicode export -y

# Export a specific session to a custom path
omnicode export 01HZ...XYZ -o ./bug-report.zip

# Exclude the global diagnostic log
omnicode export 01HZ...XYZ -o ./bug-report.zip --no-include-global-log
```

### `omnicode migrate`

Migrate local data from a legacy omnicode-cli installation to omnicode, including session history and configuration files. Runs entirely interactively, guiding you through the full process.

```sh
omnicode migrate
```

For full migration instructions, see [Migrating from omnicode-cli](../guides/migration.md).

### `omnicode upgrade`

Immediately check for the latest version and display an update prompt; exits after you make a selection. `omnicode update` is an alias for this command.

```sh
omnicode upgrade [-y]
```

For global npm, pnpm, yarn, and bun installations, `omnicode upgrade` shows update options; selecting `Install update now` runs the corresponding foreground install command. For native installations (including Windows), it downloads and verifies the new binary in the foreground and swaps it in on the next start. When the current installation method cannot be upgraded automatically, the manual update command is printed instead. Pass `-y, --yes` to skip the confirmation prompt and install the update directly.

### `omnicode vis`

Launch the session visualizer in your browser to inspect a session as it unfolds. The command starts an in-process server pointed at your local sessions, prints the URL, opens your browser, and keeps running until you press `Ctrl-C`.

```sh
omnicode vis [sessionId] [options]
```

| Parameter / Option | Description |
| --- | --- |
| `sessionId` | Open the visualizer directly to this session. When omitted, it opens the home view listing your sessions |
| `--port <number>` | Port to bind. By default an available port is picked automatically |
| `--host <host>` | Host to bind. Default: `127.0.0.1` |
| `--no-open` | Do not open the browser automatically; just print the URL |

```sh
# Start the visualizer and open the browser at the home view
omnicode vis

# Open directly to a specific session
omnicode vis 01HZ...XYZ

# Bind a fixed port and host without opening a browser (e.g. on a remote host)
omnicode vis --host 0.0.0.0 --port 8123 --no-open
```

### `omnicode provider`

Manage providers in the shell — the non-interactive equivalent of `/provider` in the TUI. Suitable for scripted deployments, CI initialization, and one-line setup on a new machine.

```sh
omnicode provider <action> [options]
```

Five actions are available:

#### `omnicode provider add <url>`

Bulk-import all providers from a custom registry (`api.json`). The command fetches the registry, creates a `[providers.<id>]` and `[models.<alias>]` entry for each item, and writes `source` metadata so the TUI refreshes providers and models from the same registry URL automatically on next startup. When a registry entry declares the `env` field, the command prints a hint naming the declared variable — set `api_key_env` in `config.toml` to use it; see [Providers and models](../configuration/providers.md).

| Parameter / Option | Description |
| --- | --- |
| `<url>` | Registry URL |
| `--api-key <key>` | Bearer token for accessing the registry. Falls back to the `OMNICODE_REGISTRY_API_KEY` environment variable if not provided; optional — omit both for public registries |

```sh
omnicode provider add https://registry.example.com/v1/models/api.json --api-key YOUR_KEY

# Or via environment variable (suitable for CI / .envrc)
OMNICODE_REGISTRY_API_KEY=YOUR_KEY omnicode provider add https://registry.example.com/v1/models/api.json

# Public registry: no key needed
omnicode provider add https://registry.example.com/v1/models/api.json
```

If a provider ID already exists, it is removed and re-created. The default model is not set automatically; you can select one later with `-m` or `/model` in the TUI.

#### `omnicode provider remove <providerId>`

Remove the specified provider and all its model aliases. If the removed provider is the one referenced by `default_model`, `default_model` is also cleared.

```sh
omnicode provider remove kohub
```

#### `omnicode provider list`

Print each configured provider on a separate line, including type, model count, and source. Add `--json` to output the raw `providers` and `models` tables for programmatic processing.

```sh
omnicode provider list
omnicode provider list --json | jq '.providers | keys'
```

#### `omnicode provider catalog list [providerId]`

Browse the public [models.dev](https://models.dev/) model catalog without modifying any configuration. Without an argument, lists all providers along with their protocol type and model count; with a `providerId`, lists all models under that provider along with their context window and capabilities. If the catalog URL cannot be reached, a built-in snapshot of the catalog is used instead.

| Parameter / Option | Description |
| --- | --- |
| `[providerId]` | Optional — the provider ID to inspect |
| `--filter <substring>` | Case-insensitive substring filter on ID or name |
| `--url <url>` | Override the catalog URL; defaults to `https://models.dev/api.json` |
| `--json` | Output matching entries as JSON |

```sh
omnicode provider catalog list
omnicode provider catalog list --filter anthropic
omnicode provider catalog list anthropic
```

#### `omnicode provider catalog add <providerId>`

Import a known provider directly from the catalog by ID. The protocol type, base URL, and model information are all supplied by the catalog — only an API key is required. Vendors whose protocol the catalog does not declare (e.g. xai, openrouter, and other vendor-specific SDKs) are imported as OpenAI-compatible and the output notes the guess; when the catalog provides no usable endpoint, `--base-url` is required. Proprietary protocols (e.g. Amazon Bedrock) cannot be imported. When the public catalog is unreachable, the import uses the built-in snapshot, so it still works offline or in blocked networks.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider ID in the catalog, e.g., `anthropic`, `openai` |
| `--api-key <key>` | Provider API key. Falls back to `OMNICODE_REGISTRY_API_KEY` if not provided; required |
| `--default-model <modelId>` | Optional — set `default_model` to `<providerId>/<modelId>` after import |
| `--base-url <url>` | Override the catalog endpoint; required when the catalog declares none (or only an env placeholder) |
| `--url <url>` | Override the catalog URL; defaults to `https://models.dev/api.json` |

```sh
omnicode provider catalog list anthropic          # Browse available models first
omnicode provider catalog add anthropic --api-key sk-ant-... --default-model claude-opus-4-7
```

#### `omnicode provider add-manual`

Add a provider you describe yourself — the "paste a base URL and a key" path. This is the shell equivalent of the `/provider` → **Add New Platform** dialog.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider ID to create |
| `--type <type>` | **Required.** Wire protocol: `openai`, `openai_responses`, `anthropic` or `google-genai` |
| `--base-url <url>` | **Required.** Endpoint base URL. Must be `http(s)` and must not embed a username or password |
| `--api-key <key>` | Provider API key. Falls back to `OMNICODE_REGISTRY_API_KEY` if not provided; exactly one of `--api-key` / `--api-key-env` is required |
| `--api-key-env <VAR>` | Name of the environment variable holding the key |

The provider's models are discovered from the endpoint. Discovery is best-effort: if it fails the provider is still saved and the reason is printed, so you can still configure models by hand.

```sh
omnicode provider add-manual my-gateway \
  --type openai \
  --base-url https://gateway.example.com/v1 \
  --api-key-env MY_GATEWAY_KEY
```

#### `omnicode provider add-builtin <providerId>`

Configure a built-in provider by ID — the same endpoints the `/provider` menu lists under known providers.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Built-in provider ID, e.g. `openai`, `anthropic`, `omnicode`, `cline` |
| `--api-key <key>` | API key. Falls back to `OMNICODE_REGISTRY_API_KEY`; exactly one of `--api-key` / `--api-key-env` is required |
| `--api-key-env <VAR>` | Read the API key from this environment variable instead of storing it |

```sh
omnicode provider add-builtin cline --api-key YOUR_API_KEY
```

#### `omnicode provider edit <providerId>`

Change the fields of a provider that already exists. Only the flags you pass are written; the rest keep their current values. By default the model list is re-read from the new endpoint and the change is reported, so a typo in a base URL fails here rather than at the first request.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider to edit |
| `--type <type>` | New wire protocol: `openai`, `openai_responses`, `anthropic` or `google-genai` |
| `--base-url <url>` | New endpoint base URL. Must be `http(s)` and must not embed a username or password |
| `--api-key <key>` | New API key. Falls back to `OMNICODE_REGISTRY_API_KEY` |
| `--api-key-env <VAR>` | Read the key from this environment variable instead of storing it |
| `--no-refresh` | Apply the change without re-reading the model list |

```sh
omnicode provider edit my-gateway --base-url https://gateway.example.com/v2
```

#### `omnicode provider auth <providerId>`

Replace a provider's credential without touching its protocol or endpoint. This is `omnicode provider edit` narrowed to the key, which makes it the safe command to reach for when a key expires or rotates: it cannot repoint the endpoint, and its model list is re-read by default so a rejected key is reported right away.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider whose key to replace |
| `--api-key <key>` | New API key. Falls back to `OMNICODE_REGISTRY_API_KEY` |
| `--api-key-env <VAR>` | Read the key from this environment variable instead of storing it |
| `--no-refresh` | Store the key without re-reading the model list |

Passing `--api-key` and `--api-key-env` together is an error: exactly one of the two is applied. Switching between them removes the other from the config, because the runtime rejects a record carrying both.

```sh
omnicode provider auth my-gateway --api-key-env MY_GATEWAY_KEY
omnicode provider auth my-gateway --api-key YOUR_API_KEY
```

::: warning
An `--api-key` value passed on the command line is visible in your shell history and to other processes on the machine while the command runs. Prefer `--api-key-env`, or set `OMNICODE_REGISTRY_API_KEY` in the environment, when the machine is not yours alone.
:::

#### `omnicode provider models <providerId>`

Show which models a configured provider can serve. Each line is a model alias — the name you pass to `--model` — pointing at a model id on the provider's endpoint. With no flag the command only reads: it prints the provider's protocol and base URL, then one line per alias with the model id, the context window, and a marker on the default one.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider to inspect |
| `--available` | Also list the models the endpoint advertises, without writing anything |
| `--refresh` | Re-read the model list from the endpoint and save it before listing |
| `--json` | Emit the provider, its models and the advertised list as JSON |

`--available` probes the endpoint's `/models` route with the credential already stored for that provider, reusing the same resolution and error wording as [`omnicode provider test`](#omnicode-provider-test-providerid) — an unauthorized or timed-out probe reads the same whichever command you run. `--refresh` is the only mode that writes: it adds the aliases the endpoint advertises, drops this provider's aliases that no longer appear, and reports how many of each changed. It is the same refresh the TUI and the scheduled background job run.

The context window is reported from `max_context_size` in the config. Discovery cannot always learn it from the endpoint and writes a conservative default instead, so set it by hand under the alias when the printed value looks too small — see [`models`](../configuration/config-files.md#models).

```sh
omnicode provider models my-gateway
omnicode provider models my-gateway --available
omnicode provider models my-gateway --refresh
```

::: warning
`--refresh` writes to `config.toml`. It removes this provider's aliases that the endpoint no longer advertises, so when the endpoint returns a shorter list than usual — a partial response, or a catalog that has genuinely shrunk — those aliases disappear from the config. Aliases belonging to other providers are never touched. A failed probe writes nothing and leaves the existing list in place.
:::

#### `omnicode provider test <providerId>`

Diagnose a configured provider without sending a real conversation. The probe runs five stages and prints each one: configuration, credential resolution, endpoint reachability, model discovery, and a minimal request against one model alias. Unauthorized, forbidden, not-found, rate-limited, timed-out and malformed-response outcomes are reported distinctly. The API key is never printed, including when an upstream error message quotes it back.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider to probe |
| `--model <alias>` | Model alias for the minimal request. Defaults to the provider's first configured alias |
| `--timeout <ms>` | Per-request network timeout in milliseconds; defaults to `10000` |

```sh
omnicode provider test cline
omnicode provider test my-gateway --model my-gateway/auto --timeout 30000
```

### `omnicode mcp`

Manage MCP servers in the shell — the non-interactive equivalent of `/mcp` and `/mcp-config` in the TUI. It reads and writes the same `mcp.json` files, so a server configured here is the server the agent connects to.

```sh
omnicode mcp <action> [options]
```

| Action | Description |
| --- | --- |
| `omnicode mcp list` | List the configured servers with their transport, state and source. Reads only — no server is contacted |
| `omnicode mcp status [name]` | Connect to the servers and report whether they answer. Exits non-zero when a probe fails |
| `omnicode mcp tools <name>` | List the tools one server advertises, from a real connection |
| `omnicode mcp inspect <name>` | Show one server: its stored configuration and its authorization state |
| `omnicode mcp add <name>` | Add a server to the user configuration |
| `omnicode mcp remove <name>` | Remove a server from the user configuration |
| `omnicode mcp enable <name>` | Enable a server without changing its configuration |
| `omnicode mcp disable <name>` | Disable a server without removing it |

`list`, `status`, `tools` and `inspect` accept `--json`; every action accepts `--cwd <dir>` to include the project-layer servers of a directory.

```sh
omnicode mcp list
omnicode mcp status
omnicode mcp add docs --command npx --arg -y --arg @modelcontextprotocol/server-filesystem --arg /tmp
omnicode mcp add linear --transport http --url https://mcp.linear.app/mcp
omnicode mcp disable docs
omnicode mcp remove docs
```

`add` accepts `--command` with repeatable `--arg` and `--env` for a local server, or `--url` with repeatable `--header` and `--bearer-token-env` for a remote one. `--no-inherit-env` keeps the Omnicode environment out of the child process; `--allow-private-network` allows a remote endpoint on a private address. The full option list is in [Model Context Protocol](../customization/mcp.md#command-line).

A stdio server is only registered here — nothing is executed until a session connects to it.

::: warning
An `--env KEY=VALUE` value is written to `mcp.json` in plaintext. Prefer `--bearer-token-env` for remote servers, and `inheritEnv: false` for local ones.
:::

### `omnicode auth`

Check whether a provider is signed in, and manage the credential behind it. Where [`omnicode provider auth`](#omnicode-provider-auth-providerid) is the scripted path — it takes a key as an argument — this is the interactive one: it reports state for every provider at a glance, and reads a new key from the terminal with the input hidden so the value never reaches your shell history, the process table, or a screenshot of your scrollback.

`list` and `status` never contact the provider. They read only what is already cached locally, so they answer "am I signed in?" instantly and cannot rotate a token as a side effect.

Every command reports one of five states:

| State | Meaning |
| --- | --- |
| `authenticated` | A usable credential is present |
| `expired` | An OAuth token has lapsed; the runtime refreshes it on the next request |
| `revoked` | The stored token was revoked and must be replaced |
| `missing` | No credential is configured for this provider |
| `none` | The provider sends no credential at all (`auth_scheme = "none"`) |

`expired` and `revoked` are deliberately distinct from `missing`: in both cases a credential exists and signing in again is the fix, while `missing` may simply be a provider you never gave a key.

#### `omnicode auth list`

Print one line per configured provider: its state, and a detail explaining how the credential resolves — for example which environment variable supplies it, or that the token is refreshable. Providers with no credential configured are listed too, so the table is a complete inventory rather than only the working ones.

| Parameter / Option | Description |
| --- | --- |
| `--json` | Emit the rows as JSON |

```sh
omnicode auth list
omnicode auth list --json
```

#### `omnicode auth status <providerId>`

Report one provider in detail, including its expiry when the stored credential carries one. An unknown provider id exits `1` and lists the ids that are configured.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider to inspect |
| `--json` | Emit the row as JSON |

```sh
omnicode auth status cline
omnicode auth status my-gateway --json
```

#### `omnicode auth login <providerId>`

Prompt for an API key with the input hidden and store it in `config.toml`. Press `Ctrl-C` or `Ctrl-D` to cancel; nothing is written. Storing a key here removes any `api_key_env` reference on the same provider, because the runtime rejects a provider carrying both.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider to store a key for |

This command handles providers that authenticate with a static API key. A provider configured for OAuth is refused with a pointer to [`omnicode login`](#omnicode-login), which drives the device-code flow; signing that provider in here would authenticate against one identity provider while writing another's configuration.

```sh
omnicode auth login my-gateway
```

::: tip
Because the key is read from the terminal rather than the command line, `omnicode auth login` is the safer way to store a secret on a shared machine. [`omnicode provider auth`](#omnicode-provider-auth-providerid) puts the key in your shell history.
:::

#### `omnicode auth logout <providerId>`

Clear a provider's stored credential and leave the provider itself configured. For an OAuth provider the cached token is deleted as well.

Signing out and deleting are different operations: this removes the credential but keeps the provider's model aliases, and never touches `default_model`. To remove the provider entirely, use [`omnicode provider remove`](#omnicode-provider-remove-providerid). A provider with nothing to clear reports so and exits `0`.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider to sign out |

```sh
omnicode auth logout my-gateway
```

#### `omnicode auth refresh <providerId>`

Force an OAuth token rotation now instead of waiting for the next request to find the token stale. Refreshable credentials rotate automatically during normal use; this is for checking that rotation works before you need it. A provider using a static API key exits `1` with an explanation, because such a key does not expire.

| Parameter / Option | Description |
| --- | --- |
| `<providerId>` | Provider to refresh |

```sh
omnicode auth refresh cline
```

## Next steps

- [Slash Commands](./slash-commands.md) — Quick reference for control commands in the interactive TUI
- [Configuration Files](../configuration/config-files.md) — Persistent configuration for `default_model`, permission mode, and other startup parameters
- [Agent Skills](../customization/skills.md) — Skill file format for directories loaded via `--skills-dir`
- [Agents and Sub-Agents](../customization/agents.md) — Built-in sub-agents, custom agent files, and main Agent selection via `--agent`
---

**Related:** [Manual index](../index.md) · [Features](../../../FEATURES.md) · [Roadmap](../../../ROADMAP.md) · [Repository](https://github.com/Hilbras/OmniCode)
