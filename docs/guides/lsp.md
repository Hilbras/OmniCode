---
title: Language server tooling (LSP)
description: The Lsp builtin, default language servers, .omnicode/lsp.toml overrides and SDK port wiring.
---

# Language server tooling (LSP)

The `Lsp` tool (spec 0021g) queries language servers over stdio for code
intelligence without changing workspace files.

## Operations

| Operation | Required arguments | Result |
| --- | --- | --- |
| `diagnostics` | `path` | Published diagnostics sorted by range (`line:col severity: message [source code]`), or `No diagnostics reported for <path>.` |
| `hover` | `path`, `line`, `character` | Hover markdown/plain text from string, `MarkupContent`, `MarkedString` or array forms |
| `definition` | `path`, `line`, `character` | Locations from `Location`/`LocationLink` responses |
| `references` | `path`, `line`, `character` | Locations with declarations included |
| `document_symbols` | `path` | Hierarchical `DocumentSymbol` children or flat `SymbolInformation` |
| `workspace_symbols` | optional `path`, optional `query` | Workspace symbols; without `path` the first enabled server whose root markers exist at the workspace root is used |

`line` and `character` are 1-based in tool arguments and converted to 0-based
LSP positions. `path` is resolved through the workspace path policy, sensitive
paths are refused without a policy, and only regular files are accepted.
`timeout_ms` is optional (100–60000 ms) and defaults to `request_timeout_ms`.
List results are capped at 200 entries with a `truncated` metadata flag; tool
output is capped at 256 KiB.

## Defaults and root detection

| Server id | Command | Extensions | Root markers |
| --- | --- | --- | --- |
| `rust` | `rust-analyzer` | `rs` | `Cargo.toml` |
| `typescript` | `typescript-language-server --stdio` | `ts`, `tsx`, `mts`, `cts`, `js`, `jsx`, `mjs`, `cjs` | `tsconfig.json`, `jsconfig.json`, `package.json` |
| `python` | `pyright-langserver --stdio` | `py`, `pyi` | `pyproject.toml`, `requirements.txt`, `setup.py`, `setup.cfg`, `tox.ini`, `Pipfile` |

Language ids map `tsx` → `typescriptreact`, `js` → `javascript`, `jsx` →
`javascriptreact`. The nearest ancestor containing a root marker (within the
workspace) becomes the server root; otherwise the workspace root is used.
When no enabled server matches the extension, the server is disabled, or the
command cannot be spawned, `Lsp` returns a typed unavailable error explaining
how to install/configure a server.

## Project overrides (`.omnicode/lsp.toml`)

```toml
request_timeout_ms = 15000         # 100–60000 (default 15000)
initialize_timeout_ms = 10000      # 100–60000 (default 10000)
diagnostics_timeout_ms = 1500      # 1–60000 (default 1500)

[servers.rust]
command = "rust-analyzer"
args = []
env = { RA_LOG = "info" }
extensions = ["rs"]
root_markers = ["Cargo.toml"]
# disabled = true
# initialization_options = { checkOnSave = true }
# language_ids = { rs = "rust" }

[servers.go]                        # new custom language
command = "gopls"
args = []
extensions = ["go"]
root_markers = ["go.mod"]
```

Unknown keys, empty commands/extensions and custom servers missing
`command`/`extensions` are typed config errors. Custom server ids are
selected by their `extensions`; `language_ids` overrides extension → languageId
mapping.

**Trust:** `.omnicode/lsp.toml` server overrides (including `command`/`args`/`env`)
load only for a **trusted** workspace (the TUI trust gate, or `<home>/trust.json`
for headless CLI entry points). An untrusted workspace uses the built-in server
defaults only. The trust screen discloses a project LSP config before trusting,
because it runs the commands it defines.

## Lifecycle and SDK wiring

`crates/lsp` (`omnicode-lsp`) runs a JSON-RPC client over the child's
stdin/stdout with `Content-Length` framing (64 MiB cap): `initialize`/
`initialized`, automatic replies to server requests (`workspace/configuration`
returns nulls), `didOpen` and full-text `didChange`, `publishDiagnostics`
waits bounded by `diagnostics_timeout_ms`, timeout + `$/cancelRequest`, and
graceful `shutdown`/`exit`. Each session owns a default `LspPool` port rooted
at the session cwd (`SessionHandle::lsp_port()`), injected into main and
subagent `ToolContext`s via `AgentConfig.lsp_port`.
`HarnessOptions::with_lsp_port` overrides the port for embedders/tests;
`lsp_port_for(workspace)` builds a default pool port directly. Clients are
reused per `(server id, root)` and dead clients are evicted on the next
request.
