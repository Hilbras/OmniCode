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
2. **Permission policy** evaluates the mode table plus hard-deny paths, sensitive files and
   out-of-workspace access.
3. **Shell policy** parses `Bash` commands with tree-sitter-bash; dangerous commands ask and
   exec-policy rules can deny in every mode.
4. **Hooks** run after static/shell denies and before approval; an approve can never override a
   static deny.
5. **Approval** is the last step only when the decision is `ask`.

`manual` asks for nearly everything, `auto` asks for risky actions, `yolo` never asks — but
hard-denied paths and shell-policy denies still apply in every mode, including `yolo`.

## Hard-deny and sensitive files

Default hard-deny: `~/.ssh/**`, `~/.aws/**`, `~/.gnupg/**`, `**/.env`, `**/.env.*`. A hard deny is
refused regardless of mode or approval. Sensitive files and outside-workspace writes escalate to
`ask` in `auto` mode.

## Sandbox

Shell commands can run inside bubblewrap: workspace read-write (or read-only plus `write_roots`),
system paths read-only, `/tmp` tmpfs, namespaces unshared (user, uts, pid, ipc; net denied unless
shared). Modes: `off`, `auto`, `required`. A backend pin never substitutes another backend.

## Egress

All outbound HTTP uses `crates/egress` over rustls:

- https only (plain http only with `allow_private_network`);
- no credentials embedded in URLs;
- private/loopback targets refused unless allowed;
- each redirect hop re-validated, redirects bounded;
- response body and redirect counts bounded.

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
