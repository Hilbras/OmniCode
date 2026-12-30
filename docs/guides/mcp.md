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
`inherit_env`, `env`, `startup_timeout_ms` and `tool_timeout_ms`. A disabled server is skipped.
`disabled_tools` takes precedence over `enabled_tools`; `*` matches all tools. A `deferred`
server's tools stay hidden until the model calls `SelectTools` with the tool name.

Remote HTTP/SSE fields are `url`, `headers`, `bearer_token_env_var`, `auth` (`oauth` enables the OAuth token
store), `allow_private_network`, `startup_timeout_ms` and `tool_timeout_ms`. `bearer_token_env_var` injects
`Authorization: Bearer <token>` from the named environment variable, replacing any configured
`Authorization` header; a missing or empty variable is a config error.

## Transports

| Transport | Status |
| --- | --- |
| `stdio` | Implemented — child process, newline-delimited JSON-RPC |
| `in-process` | Implemented for tests and embedded servers |
| `http` | Implemented — Streamable HTTP (JSON or SSE responses, `Mcp-Session-Id` round-trip, session DELETE on close) |
| `sse` | Implemented — legacy SSE (GET event stream, `endpoint` event/POST, reconnect backoff, `Last-Event-ID`) |

Stdio children run with a sanitized environment (PATH, HOME, TMPDIR, TERM, LANG unless
`inherit_env` is true) plus configured overrides. The command is resolved through the policy layer.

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

In the TUI, `/mcp` opens the server manager: add, edit, test and remove servers. The changes are
saved to `~/.omnicode/mcp.json`.

## Planned

`list_changed` handling, elicitation fail-closed, resources/prompts result shapes, conformance
fixtures and TUI/CLI surfaces (`0030c`) remain in Wave 2. A GET SSE listener is optional and not
opened by the 0030a HTTP transport.
