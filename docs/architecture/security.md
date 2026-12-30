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
| Plugin / skill / hook → code | Declarative manifests, explicit permissions, fail-open hooks |
| Session storage | Hash-chained logs, atomic writes, typed corruption handling |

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
   static deny.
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
`ask` in `auto` mode.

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
substitutes another backend. Required mode refuses when no usable backend exists.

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
  `network_shared`) the command is refused with the existing hosts copy.

## Secrets

- Provider API keys live in `~/.omnicode/credentials.json` (mode 0600) or environment variables.
- Keys are injected only by the egress broker at request time; tool children receive a minimal
  environment.
- MCP stdio children run with a sanitized environment unless `inherit_env` is set.
- Hooks receive only a minimal environment whitelist plus their rule `env`.
- Memory records marked `secret` never reach retrieval, prompt injection, exports or providers.

## Memory trust

Agent-authored memories start `unverified` and cannot promote themselves. Only the user can confirm
to `trusted`; evidence verification or the host can promote higher. Only trusted-or-higher, active,
non-secret records auto-inject into prompts.

## Durable integrity

Every event is hash-chained with BLAKE3. Corruption is repaired to the valid prefix with a typed
error; the store never panics on a corrupt log. The SQLite projection is rebuildable and never the
source of truth.
