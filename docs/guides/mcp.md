---
title: MCP
description: Connect Model Context Protocol servers over stdio or in-process.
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
      "headers": { "Authorization": "Bearer ..." }
    }
  }
}
```

A bare map (without `mcpServers`) is also accepted. Shorthand entries with `command` default to the
stdio transport; entries with `url` default to HTTP.

## Server fields

Common fields include `enabled`, `enabled_tools`, `disabled_tools`, `deferred`, `cwd`,
`inherit_env` and `env`. A disabled server is skipped. `disabled_tools` takes precedence over
`enabled_tools`; `*` matches all tools. A `deferred` server's tools stay hidden until the model
calls `SelectTools` with the tool name.

## Transports

| Transport | Status |
| --- | --- |
| `stdio` | Implemented — child process, newline-delimited JSON-RPC |
| `in-process` | Implemented for tests and embedded servers |
| `http` | Config parsed; remote transport planned |
| `sse` | Config parsed; remote transport planned |

Stdio children run with a sanitized environment (PATH, HOME, TMPDIR, TERM, LANG unless
`inherit_env` is true) plus configured overrides. The command is resolved through the policy layer.

## Tool naming

MCP tools are exposed as `<server>__<tool>` with normalization to the model-safe character set.
The server name and tool name are preserved for routing and diagnostics.

## Policy and grants

Each server passes through command policy and naming rules. A `[policy]` `mcp.use` statement can
deny a server name so it is filtered before connecting. Tool grants can restrict which MCP tools an
agent or subagent may call. The pool tracks per-server status (connected, error, tool count) and
closes connections when a turn ends.

## Managing servers

In the TUI, `/mcp` opens the server manager: add, edit, test and remove servers. The changes are
saved to `~/.omnicode/mcp.json`.

## Planned

Streamable HTTP and legacy SSE transports, OAuth flows, `list_changed` handling, elicitation and
conformance tests are scheduled in Wave 2 (spec 0030a–c).
