---
title: Security model
description: Trust boundaries, permission layers, sandbox, egress and secret handling.
---

# Security model

OmniCode assumes the model and tool outputs are untrusted. Security is enforced in layers, each
independent of model behavior.

## Trust boundaries

| Boundary | Control |
| --- | --- |
| Model → tool calls | Permission modes, hard-deny, path policy, shell policy, hooks, approvals |
| Tool → filesystem | Path policy, read-before-write cache, plan-mode guard, sandbox |
| Tool → network | Egress broker (https only, no private targets unless allowed, redirect re-check) |
| Tool child → secrets | Egress injects provider keys; children get a minimal environment |
| Plugin / skill / hook → code | Declarative manifests, explicit permissions, plugin hooks cannot auto-approve, fail-open hooks |
| Session storage | Hash-chained logs, atomic writes, typed corruption handling, 0700 dirs / 0600 files |
| Imported sessions | Untrusted: repeated paths/hashes validated, authorization events stripped, restore confined to workspace |

## Permission layers

1. **Static admission** runs first: unknown tools, allowlists, skill grants and plan-mode guards.
2. **Policy statements** (`[policy]`): ordered allow/deny statements assembled repo < user < org <
   managed. A `tool.use` deny refuses the call before permission/approval; an allow only clears the
   statement gate and never grants permission or turns `ask` into `allow`. Provider, MCP, skill,
   plugin and web search gates filter their catalogs/connections; `integration.connect` and
   `integration.use` are host-facing gates. Policy statements are separate from provider config and
   credentials, and last match wins with `*`/`?` wildcards.
3. **Permission policy** composes through the policy algebra (`crates/agent/src/policy_algebra.rs`):
   mode defaults (`Rules`, last match wins), a higher-precedence path/safety `Override` layer
   (sensitive files, out-of-workspace writes, unrestricted workspace-side-effect tools), and saved
   session approvals as a `Fallback` layer that settles only `Ask` — it never overrides `Deny` or
   `Allow`. Hard-deny paths and Bash hard-deny tokens always return `Deny` first. `preview_call`
   returns the same decision without side effects.
4. **Shell policy** parses `Bash` commands with tree-sitter-bash; dangerous commands ask and
   exec-policy rules can deny in every mode.
5. **Hooks** run after static/shell denies and before approval; an approve can never override a
   static deny. Plugin-contributed hooks may block or allow but can never auto-approve
   (`allow_approve = false`); a plugin hook with the same command never suppresses a config hook.
6. **Approval** is the last step only when the decision is `ask`.

`manual` asks for nearly everything, `auto` asks for risky actions, `yolo` never asks — but
hard-denied paths and shell-policy denies still apply in every mode, including `yolo`.

Policy evaluation supports `*`/`?` wildcards and explicit-only actions (`artifact_publish`): only
an allow rule naming the action grants it; a blanket or wildcard allow answers `ask` instead, while
deny/ask patterns still apply. Path actions (`read`, `edit`, `external_directory`) use case-aware
matching: Windows paths (`C:/…`, `//server/…`, `\\server\…`, and namespaced Windows tails) ignore
case on every host, POSIX workspace sandboxes (`wrk_…:/…`) stay case-sensitive, and machine-prefixed
paths consult a machine case-insensitivity hook when known.

## Hard-deny and sensitive files

Default hard-deny: `~/.ssh/**`, `~/.aws/**`, `~/.gnupg/**`, `**/.env`, `**/.env.*`. A hard deny is
refused regardless of mode or approval. Sensitive files and outside-workspace writes escalate to
`ask` in `auto` mode. The Bash hard-deny scan reconstructs shell words (quotes, backslashes,
`$HOME`/`${HOME}`, simple `var=path` assignments, `cd`/`pushd` directory changes) so quoting and
relative-path tricks do not hide a hard-denied path from the policy layer; the OS sandbox remains
the enforcement boundary. Path resolution follows dangling symlinks, so a workspace symlink aimed
outside the workspace cannot hide its target, and `additional_dirs` roots that are `/`, home, or
ancestors of home/the workspace are rejected. Project `.omnicode/local.toml` additional dirs and
`.omnicode/lsp.toml` server overrides load only for a trusted workspace (the TUI trust gate, or
`<home>/trust.json` for headless CLI entry points).

## Sandbox

Shell commands can run inside an OS sandbox. Linux backends: bubblewrap (`bwrap`) for namespace and
mount isolation with a private `/tmp`; Landlock (`landlock`) for filesystem read/write/exec
allow-listing (workspace rw or read-only plus `write_roots`, system paths read-only) and TCP denial
unless `network_shared`; seccomp-bpf (`seccomp`) for denying privileged syscalls with `EPERM`; and
`bwrap+landlock` for bubblewrap namespaces plus Landlock rules applied inside the sandbox by the
`omnicode-sandbox-exec` helper. macOS uses Seatbelt (`sandbox-exec -p <profile>`) with the same
workspace/system/`write_roots`/network/`deny_read_paths` policy; Windows has a pure AppContainer +
Job Object plan builder and API capability probe. `deny_read_paths` is enforced by Landlock and
Seatbelt (plain `bwrap` and `seccomp` refuse it; AppContainer models it in its plan). Optional
cgroup v2 memory/pids limits apply when a writable delegated cgroup root is available. Modes:
`off`, `auto`, `required`; auto chooses by `bwrap`, `bwrap+landlock`, `landlock`, `seccomp`,
`seatbelt`, `appcontainer` order (non-native probes unavailable) and a backend pin never
substitutes another backend. Required mode refuses when no usable backend exists. Auto mode also
fails closed (`Denied`, never unsandboxed) when the selected backend fails to build, when
`deny_read_paths` is configured but no capable backend is available, and when AppContainer
execution is not wired. `write_allowlist` entries are canonicalized before containment is checked
so a workspace symlink cannot widen the ruleset; the seccomp filter rejects the x86_64 x32 ABI bit
(`0x4000_0000`) and `clone3`.

## Egress

All outbound HTTP uses `crates/egress` over rustls:

- https only (plain http only with `allow_private_network`);
- no credentials embedded in URLs;
- private/loopback targets refused unless allowed;
- each redirect hop re-validated, redirects bounded;
- response body and redirect counts bounded.
- **Sandboxed Bash egress**: exec-policy `hosts` amendments run through a per-run loopback proxy
  with a random token, host allowlist (exact/`*.suffix`), server-side credential header injection
  for plain HTTP, DNS pinning with private-address refusal, and a minimal proxy-only child
  environment (secret env vars dropped). HTTPS `CONNECT` tunnels are allowlisted and DNS-pinned but
  not TLS-terminated. Without a proxy path (network-isolated sandbox and no explicit
  `network_shared`) the command is refused with the existing hosts copy. Because proxy environment
  variables are cooperative, a `hosts` rule is not a hard confinement boundary for an uncooperative
  process without an isolated network namespace.
- Private-address checks also reject NAT64 (`64:ff9b::/32`), 6to4 (`2002::/16`), Teredo
  (`2001::/32`), multicast, site-local, `0.0.0.0/8`, multicast and reserved IPv4 ranges.
- The broker rejects control characters in header names/values (no bare CR/LF smuggling), and
  SSE/stdio MCP streams are size-bounded.
- Known limitation: because credential injection happens on plain HTTP proxy requests (HTTPS
  `CONNECT` tunnels are not terminated), a configured credential host reached over plain `http://`
  in the broker receives its credential in cleartext; the broker accepts any port for allowed
  hosts.

## Secrets

- Provider API keys live in `~/.omnicode/credentials.json` (mode 0600) or environment variables.
- Keys are injected only by the egress broker at request time; tool children receive a minimal
  environment.
- MCP stdio children run with a sanitized environment unless `inherit_env` is set. Unless
  `allow_workspace_command` is set, interpreter inline/loader flags (`node -e`, `python3 -m`,
  `sh -c`, ...), runner commands in the workspace (`npm`/`npx`/`cargo`/`make`, ...) and
  code-injecting environment keys (`NODE_OPTIONS`, `PYTHONPATH`, `LD_PRELOAD`, ...) are refused.
  Remote `bearer_token_env_var` may only name `MCP_*` or `OMNICODE_*` variables.
- Hooks receive only a minimal environment whitelist plus their rule `env`.
- Memory records marked `secret` never reach retrieval, prompt injection, exports or providers.

## Memory trust

Agent-authored memories start `unverified` and cannot promote themselves. Only the user can confirm
to `trusted`; evidence verification or the host can promote higher. Only trusted-or-higher, active,
non-secret records auto-inject into prompts.

## Local daemon

The local daemon binds `<home>/daemon.sock` (0600) and loopback TCP (ephemeral port by default).
A per-start 32-byte token in `<home>/daemon.token` (0600) and optional `OMNICODE_PASSWORD` are
compared constant-time; the browser bootstrap moves the token out of a URL fragment into an
HttpOnly, SameSite=Strict session cookie with `read`/`interactive` grants (never `admin`; `admin`
is limited to root secrets). Admission enforces exact Host and Origin allowlists, exact CORS,
body-size limits, per-credential token-bucket rate limits, request ids and a structured error
envelope. Shutdown is admin-only and removes the socket, pid and per-start token files; only one
daemon may run per home (`daemon.lock` flock). WebSocket upgrades use single-use 30 s tickets
(or bearer/cookie auth), replay with an explicit `seq` cursor, and enforce one exclusive writer
lease per session (30 s TTL) while allowing multiple observers; approvals/questions broadcast only
to interactive connections and fail closed when none are connected or on timeout, and question
answers are recorded as durable `note` events. Client frames are a typed `extra = forbid`
contract (unknown keys rejected with the offending key's JSON pointer), live events are encoded
once into a server-scoped feed and offered non-blockingly to per-connection bounded queues
(4,096 frames) so a slow or malicious reader is evicted alone (`subscriber_overflow`) without
stalling the agent or other clients, and the REST/WS contract is generated from Rust types with
a drift gate (`omnicode daemon schema --check`). Terminal routes use the same grants: starting a
terminal, writing input, resizing, renaming, minting tickets, promoting and closing require
`interactive`; attach tickets are opaque single-use 30 s values; on `/ws` only the controller may
send input or resize binary frames (observers get `forbidden_grant`), malformed binary frames are
rejected without closing the socket, and a stalled observer is disconnected by its byte budget
rather than buffering without bound. Settings routes never return secrets: `GET
/api/v1/config` redacts key-like values (`api_key`, `token`, `custom_headers` values, …),
provider entries store only env-var names (`api_key_env`) and keys live in the 0600 credential
store, and `POST /providers/{id}/check` reports the SDK's own key-free error text. Config and
provider edits are admin-only; the MCP document (`mcp.json`) is written atomically (0600) and a
managed config document (`OMNICODE_MANAGED_CONFIG`, default `/etc/omnicode/config.toml`) locks
the sections it sets (`403 managed_policy`) and is enforced by the SDK runtime config, not only
displayed by the API. MCP stdio commands pass the workspace command policy, and OAuth tokens
live in `<home>/oauth/mcp.json` (0600). FS routes resolve every path through the agent's
`PathPolicy` (workspace + extra roots + `[permissions].hard_deny` + sensitive patterns) and
answer `403 forbidden_path` otherwise; uploads are basename-only, content-addressed and 0600
under `<home>/uploads/<session>/`, bounded by the request body limit; GUI client state lives in
`<home>/gui/state.json` (0600, bounded); `/api/v1/debug/*` exposes raw store state and is
admin-only and off by default (`[daemon].debug = true` or `OMNICODE_DAEMON_DEBUG=1`, otherwise
`403 debug_disabled`).

## Durable integrity

Every event is hash-chained with BLAKE3. Corruption is repaired to the valid prefix with a typed
error; the store never panics on a corrupt log. The SQLite projection is rebuildable and never the
source of truth. Blob keys must be 64-character lowercase hex digests (no path traversal). Session
archive import caps entry count/size (zip-bomb guard) and legacy JSON import drops authorization
state (`note.permission_mode`, `approval_decided`, swarm/plan toggles, `compaction_applied`).
History restore/revert resolves recorded paths and refuses any target outside the session
workspace (including symlink targets). Wire scanning and import agree on byte offsets (raw lines,
CRLF-safe, blank lines rejected by import).
