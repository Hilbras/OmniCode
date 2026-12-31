---
title: MCP
description: Connect Model Context Protocol servers over stdio, Streamable HTTP, legacy SSE or in-process.
---

# MCP

OmniCode is an MCP client. It connects configured servers, lists their tools and exposes permitted
tools to the model under a namespaced name.

## Configuration

Servers live in `~/.omnicode/mcp.json`:

```json
{
  "mcpServers": {
    "filesystem": {
      "command": "npx",
      "args": ["-y", "@modelcontextprotocol/server-filesystem", "/workspace"],
      "env": { "NODE_ENV": "production" }
    },
    "remote": {
      "transport": "http",
      "url": "https://mcp.example.com/mcp",
      "headers": { "X-Tenant": "acme" },
      "bearer_token_env_var": "MCP_TOKEN"
    }
  }
}
```

A bare map (without `mcpServers`) is also accepted. Shorthand entries with `command` default to the
stdio transport; entries with `url` default to HTTP.

## Server fields

Common fields include `enabled`, `enabled_tools`, `disabled_tools`, `deferred`, `cwd`,
`inherit_env`, `env`, `startup_timeout_ms`, `tool_timeout_ms`, `elicitation` (default
`false`) and `elicitation_allowlist` (default empty; `*` allowed). A disabled server is skipped.
`disabled_tools` takes precedence over `enabled_tools`; `*` matches all tools. A `deferred`
server's tools stay hidden until the model calls `SelectTools` with the tool name.

Remote HTTP/SSE fields are `url`, `headers`, `bearer_token_env_var`, `auth` (`oauth` enables the OAuth token
store), `allow_private_network`, `startup_timeout_ms` and `tool_timeout_ms`. `bearer_token_env_var` injects
`Authorization: Bearer <token>` from the named environment variable, replacing any configured
`Authorization` header; a missing or empty variable is a config error. Only variables named
`MCP_*` or `OMNICODE_*` may be read from the ambient process environment (other names are
refused, so a config cannot forward provider keys).

## Transports

| Transport | Status |
| --- | --- |
| `stdio` | Implemented — child process, newline-delimited JSON-RPC |
| `in-process` | Implemented for tests and embedded servers |
| `http` | Implemented — Streamable HTTP (JSON or SSE responses, `Mcp-Session-Id` round-trip, session DELETE on close) |
| `sse` | Implemented — legacy SSE (GET event stream, `endpoint` event/POST, reconnect backoff, `Last-Event-ID`) |

Stdio children run with a sanitized environment (PATH, HOME, TMPDIR, TERM, LANG unless
`inherit_env` is true) plus configured overrides. The command is resolved through the policy layer.
Unless `allow_workspace_command` is set, the policy also refuses interpreter inline/loader flags
(`node -e`, `python3 -m`, `sh -c`, `perl -e`, ...), runner commands that execute workspace content
(`npm`/`npx`/`yarn`/`pnpm`/`cargo`/`make`/`uv`/... when the spawn cwd is inside the workspace) and
code-injecting environment keys (`NODE_OPTIONS`, `PYTHONPATH`, `LD_PRELOAD`, `LD_LIBRARY_PATH`,
`PERL5OPT`, `RUBYOPT`, `BASH_ENV`, ...). Stdio and SSE lines/events are size-bounded.

Legacy SSE opens `GET` with `Accept: text/event-stream`, waits for the server's `endpoint` event,
POSTs JSON-RPC requests to that endpoint and reads responses from `message` events. Relative
endpoints resolve against the SSE URL and must pass endpoint admission; credentials in an endpoint
are rejected. A dropped stream reconnects with exponential backoff (200 ms up to 5 s, reset on
messages) and sends the last event id as `Last-Event-ID`; pending requests resume after reconnect.
`close()` aborts the reader and fails pending requests with `Closed`.

Streamable HTTP sends each JSON-RPC request as a `POST` through the egress broker with
`Accept: application/json, text/event-stream`, `Content-Type: application/json` and
`MCP-Protocol-Version: 2025-06-18`. Responses may be a single JSON body or an SSE stream; server
notifications received on the stream are queued, and the matching JSON-RPC response is returned.
The `Mcp-Session-Id` response header is persisted and echoed on later requests; `close()` sends a
best-effort `DELETE` with the session id. JSON bodies are capped by the egress response limit and
SSE payloads share the 8 MiB cumulative cap; request timeouts wrap the full POST + stream read,
`startup_timeout_ms` governs `initialize`, and dropping the request cancels it. Transport errors
map to typed `McpError` values (`Policy`, `Config`, `Http`, `Timeout`, `Protocol`, `Rpc`).

## OAuth

Set `"auth": "oauth"` on an HTTP or SSE server to authenticate with OAuth 2.0:

```json
{
  "mcpServers": {
    "remote": {
      "transport": "http",
      "url": "https://mcp.example.com/mcp",
      "auth": "oauth"
    }
  }
}
```

The flow (`omnicode_mcp::oauth_flow`) discovers protected-resource metadata
(`/.well-known/oauth-protected-resource[<path>]`), authorization-server metadata
(`/.well-known/oauth-authorization-server`, falling back to
`/.well-known/openid-configuration`), performs dynamic client registration for a public PKCE
client, binds a `127.0.0.1` loopback `/callback` listener, opens the authorization URL in the
system browser (or prints it to stderr when headless), exchanges the code with PKCE and saves the
entry keyed by canonical server URL in `<home>/oauth/mcp.json` (directory 0700, file 0600, atomic
writes). Expired tokens refresh once using the stored refresh token before the next MCP request;
`revoke_oauth_token` posts revocation and removes the local entry. Every OAuth URL (resource,
issuer, authorization, token, registration, revocation) passes endpoint admission — http(s) only,
private/loopback targets refused unless `allow_private_network` is set, and URLs with embedded
credentials always rejected. `oauth_status` / `McpClient::oauth_status()` expose token state
(`has_tokens`, `has_refresh_token`, `expired`, `expires_at`, `client_id`) without token material.
When `bearer_token_env_var` is also set, the static bearer environment variable takes precedence
over OAuth.

Interactive commands/surfaces for starting or revoking an OAuth login are part of `0030c`; the
library API is `omnicode_mcp::oauth_flow::{begin_login, login_oauth, PendingLogin}` and
`omnicode_mcp::oauth_token::{ensure_valid_token, refresh_oauth_token, revoke_oauth_token}`.

## Server-initiated requests, list changes & result shapes

Elicitation is fail-closed: `initialize` advertises the `elicitation` client capability only
when `elicitation = true` and the server name is allowlisted, and
`McpClient::admit_elicitation(message)` refuses otherwise (`elicitation disabled`,
`server <name> is not allowed to elicit`, or empty message). Server-initiated requests and
notifications are queued by transports (`McpClient::drain_notifications`) and never block a
client call; sampling is not implemented.

`notifications/tools/list_changed`, `notifications/prompts/list_changed` and
`notifications/resources/list_changed` are collected by `Pool::refresh_changed()` (returns
`PoolChanges { tools, prompts, resources }` and refreshes cached tool lists).
`McpConnections::refresh_registry(&mut registry)` removes stale MCP tools and registers the
refreshed list, so added tools appear and removed tools disappear without reconnecting.

Resources and prompts have typed verified result shapes via
`list_resources_typed`, `read_resource_typed`, `list_prompts_typed` and `get_prompt_typed`
(`ResourceDefinition`/`ResourceContent`/`PromptDefinition`/`PromptMessage` models); malformed
payloads return typed protocol errors.

## Tool naming

MCP tools are exposed as `<server>__<tool>` with normalization to the model-safe character set.
The server name and tool name are preserved for routing and diagnostics.

## Policy and grants

Each server passes through command policy and naming rules; HTTP/SSE endpoints also pass endpoint
policy: private/loopback/link-local targets are refused unless `allow_private_network` is set, and
credentials embedded in a URL are always rejected (all requests go through the rustls egress broker,
which re-checks redirects and never sends credentials cross-origin). A `[policy]` `mcp.use`
statement can deny a server name so it is filtered before connecting. Tool grants can restrict
which MCP tools an agent or subagent may call. The pool tracks per-server status (connected,
error, tool count) and closes connections when a turn ends.

## Managing servers

In the TUI, `/mcp` opens the server manager: add, edit, test, enable/disable, remove and (for
`auth = "oauth"` remote servers) start OAuth login. Rows show OAuth token state (`oauth: token
valid`, `oauth: token expired`, `oauth: login required`) alongside the transport; `Test
connection` connects, lists tools and pings the server. `OAuth login` prints the authorization URL
in the page status, opens the system browser when a display is available (set
`OMNICODE_NO_BROWSER=1` for headless), and stores the token after the loopback callback.

CLI administration uses the same `~/.omnicode/mcp.json`:

```bash
omnicode mcp list
omnicode mcp add filesystem --command npx --arg -y --arg @modelcontextprotocol/server-filesystem
omnicode mcp add remote --url https://mcp.example.com/mcp --auth oauth
omnicode mcp add local --url http://127.0.0.1:8080/mcp --allow-private-network --bearer-env MCP_TOKEN
omnicode mcp test remote
omnicode mcp disable remote
omnicode mcp enable remote
omnicode mcp remove remote
```

`list` prints `name`, transport, enabled/disabled, auth summary (`oauth`, `bearer-env`, `-`) and
target. `test` performs a real `initialize` + `tools/list` + `ping` and reports tool count and
OAuth token state.

## Known gaps

Known limitations are tracked in `specs/0030-mcp-remote.md` (Known gaps): no standing GET SSE
listener for Streamable HTTP, server-initiated requests are queued rather than answered
(sampling unsupported), no interactive elicitation answers, no agent-facing resource/prompt
tools, and OAuth browser opening is limited to `open`/`xdg-open` with headless URL printing.
