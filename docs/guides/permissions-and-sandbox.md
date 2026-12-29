---
title: Permissions & sandbox
description: Permission modes, hard-deny rules, shell policy, approvals and the bubblewrap sandbox.
---

# Permissions & sandbox

OmniCode evaluates every tool call through layered checks before anything executes:

1. **Static admission** — unknown tool, deferred-tool gating, active-skill grant, plan-mode write
   guard.
2. **Policy statements** — ordered `[policy]` `allow`/`deny` statements; a `tool.use` deny refuses
   the call, while an allow never grants permission.
3. **Permission policy** — mode table, hard-deny paths, sensitive files, out-of-workspace writes,
   session approvals.
4. **Shell policy** — tree-sitter-bash dangerous-command guard and data-only exec-policy rules.
5. **External hooks** — `PreToolUse` hooks run after static/policy denies and before interactive
   approval; an approve can never override a static or hard deny.
6. **Interactive approval** — only when the decision is `ask`.

## Permission modes

| Mode | Behavior |
| --- | --- |
| `manual` | Only builtin read-only tools auto-run; everything else asks. |
| `auto` | Routine edits and session/workspace tools run; risky actions, external side effects, sensitive files and out-of-workspace writes ask. |
| `yolo` | Everything runs except hard-denied paths and shell-policy denies. |

Set the default in config (`[permissions] mode = "auto"`) or switch with `/permission`, `/yolo`,
`/auto`, or `Shift+Tab` for plan mode. Plan mode blocks workspace writes except the session plan
file.

## Policy statements

`[policy]` statements gate providers, tools, integrations, MCP servers, skills, plugins and web
search providers independently of provider config and credentials:

```toml
[policy]
statements = [
  { effect = "deny", action = "provider.use", resource = "*" },
  { effect = "allow", action = "provider.use", resource = "anthropic" },
  { effect = "deny", action = "tool.use", resource = "shell:git push *" },
  { effect = "deny", action = "tool.use", resource = "edit:*secret*" },
  { effect = "deny", action = "mcp.use", resource = "untrusted" },
  { effect = "deny", action = "plugin.use", resource = "legacy-*" },
]
```

Statements use `*`/`?` wildcards, last match wins, and layers rank repo < user < org < managed. A
`tool.use` resource is `<perm-action>:<resource>` (`shell:<command>`, `read:<path>`, `edit:<path>`,
`grep:<pattern>`, `glob:<pattern>`, `skill:<name>`, `websearch:<query>`, or lowercase tool name with
`*`). `tool.use` is gate-only: `deny` refuses the call before approval, while `allow` never clears
an `ask` from the permission mode. See [Configuration](../reference/configuration.md#policy) for
all actions and legacy `enabled_providers`/`disabled_providers` migration.

## Hard-deny and sensitive paths

`[permissions].hard_deny` defaults to:

```toml
hard_deny = ["~/.ssh/**", "~/.aws/**", "~/.gnupg/**", "**/.env", "**/.env.*"]
```

Hard-denied paths are refused in every mode, including `yolo`, and a hook approve cannot override
them. Sensitive paths and writes outside the workspace escalate to `ask` in `auto` mode. The path
policy also checks Bash commands for tokens touching hard-denied or sensitive files.

Additional workspace roots from `[workspace] additional_dirs` and `/add-dir <path>`
(`.omnicode/local.toml`) count as inside the workspace for path policy and are listed in the prompt
environment section; hard-deny and sensitive-file rules still apply inside them.

## Session approvals

Choosing **Approve for this session** records the action fingerprint (tool + canonical args, or the
exact Bash command) as `approval_decided` with `decision = "allow_session"`. Later calls with the
same fingerprint skip the prompt for that session.

## Shell policy

### Dangerous-command guard

Enabled by default (`[permissions].dangerous_command_guard = true`; disable with
`OMNICODE_DANGEROUS_COMMAND_GUARD=false`). Commands are parsed with tree-sitter-bash into a virtual
view of reads, writes and network operations. Known destructive patterns ask even in `yolo` mode.

### Exec policy

A data-only JSON file referenced by `[permissions].exec_policy` (relative paths resolve against the
OmniCode home, never the workspace). Rules match command prefixes and return `allow`, `ask` or
`forbidden`; `forbidden` denies in every mode. A broken policy file fails closed.

## Sandbox

Shell commands can run inside a bubblewrap (`bwrap`) sandbox. `[sandbox]` fields:

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Enforce the sandbox when available |
| `mode` | derived (`auto` when enabled) | `off`, `auto`, `required` |
| `backend` | none | Backend pin (`bwrap`); a pin never substitutes another backend |
| `network_shared` | `false` (true when `net_allow` is non-empty) | Share the host network namespace |
| `net_allow` | `[]` | Network allowlist for sandboxed processes |
| `write_roots` | `[]` | Workspace write allowlist (rest read-only when set) |

The sandbox profile binds the workspace read-write (or read-only plus `write_roots`), system paths
read-only, `/tmp` as tmpfs, and unshares user, uts, pid, ipc and (by default) net namespaces. It
runs with `--die-with-parent --new-session`.

Modes:

- `off` — never wrap commands.
- `auto` — wrap when a backend is available; otherwise run directly and record the reason.
- `required` — refuse to run when no backend is available.

## Egress broker

All outbound HTTP goes through `crates/egress`:

- HTTPS only (plain HTTP only with `allow_private_network`).
- Credentials embedded in URLs are rejected.
- Loopback and private targets are refused unless `allow_private_network` is set.
- Every redirect hop is re-validated; redirects are followed manually.
- Response body size and redirect count are bounded.
- Provider keys are injected at request time and never exposed to tools or children.
