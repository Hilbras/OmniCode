---
title: Permissions & sandbox
description: Permission modes, hard-deny rules, shell policy, approvals and Linux sandbox backends.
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

Shell commands can run inside an OS sandbox. `[sandbox]` fields:

| Field | Default | Meaning |
| --- | --- | --- |
| `enabled` | `true` | Enforce the sandbox when available |
| `mode` | derived (`auto` when enabled) | `off`, `auto`, `required` |
| `backend` | none | Backend pin (`bwrap`, `bwrap+landlock`, `landlock`, `seccomp`, `seatbelt`, `appcontainer`); a pin never substitutes another backend |
| `network_shared` | `false` (true when `net_allow` is non-empty) | Share the host network namespace |
| `net_allow` | `[]` | Network allowlist for sandboxed processes |
| `write_roots` | `[]` | Workspace write allowlist (rest read-only when set) |
| `deny_read_paths` | `[]` | Paths that must not be readable (Landlock and Seatbelt; `bwrap`/`seccomp` refuse) |
| `cgroup_memory_mb` | none | Optional cgroup v2 `memory.max` limit (MiB) |
| `cgroup_pids_max` | none | Optional cgroup v2 `pids.max` limit |

Linux backends:

| Backend | Isolation |
| --- | --- |
| `bwrap` | Bubblewrap namespaces/mounts: workspace rw (or ro + `write_roots`), system paths ro, private `/tmp`, user/uts/pid/ipc/net namespaces; refuses `deny_read_paths`. |
| `landlock` | Landlock ruleset: filesystem allow-list (read/write/exec) and TCP bind/connect denial (ABI v4+) unless `network_shared`; no private `/tmp`, host `/tmp` stayed denied; pre-exec. |
| `seccomp` | seccomp-bpf deny-list of privileged syscalls (`ptrace`, `mount`, modules, `bpf`, `userfaultfd`, `unshare`, …) returning `EPERM`, with `no_new_privs`; normal commands still run. |
| `bwrap+landlock` | Bubblewrap namespaces plus the Landlock ruleset applied inside the sandbox by `omnicode-sandbox-exec`; supports `deny_read_paths`. |
| `seatbelt` (macOS) | `sandbox-exec -p <profile>` SBPL profile: deny default, read-only system paths, workspace rw (or ro + `write_roots`), tmp writable, network denied unless `network_shared`, trailing `deny file-read*` rules for `deny_read_paths`. |
| `appcontainer` (Windows) | Pure AppContainer + Job Object plan builder and Win32 capability probe (`userenv.dll`/`kernel32` exports): capabilities (`internetClient` only with `network_shared`), workspace/allowlist paths, deny-read list, memory/pids → Job limits. |

Automatic selection order is `bwrap`, `bwrap+landlock`, `landlock`, `seccomp`, `seatbelt`,
`appcontainer`; non-native backends probe unavailable, so macOS selects `seatbelt` and Windows
probes `appcontainer`. When `deny_read_paths` is non-empty, only `bwrap+landlock`, `landlock`,
`seatbelt` and `appcontainer` are considered for auto selection; an explicit pin that is
unavailable (or cannot enforce the policy) refuses instead of substituting. Auto mode fails
closed (`Denied`, never unsandboxed) when the selected backend fails to build, when
`deny_read_paths` is set but no capable backend is available, or when the Windows `appcontainer`
backend is selected (its process/ACL/Job application is not yet wired into the task launcher; the
pure builder and probe remain available for tooling and conformance). `bwrap+landlock` needs the `omnicode-sandbox-exec` helper beside the executable (or in
an ancestor, `PATH`, or `OMNICODE_SANDBOX_HELPER`); without it the composed backend probes
unavailable and auto selection falls to `landlock`. `deny_read_paths` are enforced by splitting an
allowed directory into create/remove rights on the parent plus explicit rules for non-denied
children (symlinks are not followed; new files created directly in a directory containing a denied
path are not readable). `write_allowlist` entries are canonicalized and re-checked against the
workspace so a workspace symlink cannot widen the Landlock ruleset. The seccomp filter rejects the
x86_64 x32 ABI bit (`0x4000_0000`) and `clone3`. Optional cgroup v2 limits use a writable delegated root
(`OMNICODE_SANDBOX_CGROUP_ROOT`, default `/sys/fs/cgroup`); unprivileged hosts usually report
cgroup limits unavailable.

Modes:

- `off` — never wrap commands.
- `auto` — wrap when a backend is available; otherwise run directly and record the reason (a
  probed backend that fails to build, or a configured `deny_read_paths`, still refuses).
- `required` — refuse to run when no backend is available. Background Bash tasks strip bwrap's
  `--die-with-parent` so detached tasks are not killed when the spawning turn thread exits.

## Egress broker

All outbound HTTP from the core goes through `crates/egress`:

- HTTPS only (plain HTTP only with `allow_private_network`).
- Credentials embedded in URLs are rejected.
- Loopback and private targets are refused unless `allow_private_network` is set.
- Every redirect hop is re-validated; redirects are followed manually.
- Response body size and redirect count are bounded.
- Provider keys are injected at request time and never exposed to tools or children.

### Sandboxed Bash egress (exec-policy `hosts`)

When an exec-policy rule matches with a `hosts` allowlist, Bash starts a per-run **local egress
broker** on a loopback ephemeral port:

- The proxy URL contains a random per-run token (`http://omnicode:<token>@127.0.0.1:<port>`);
  requests without it get `407 Proxy Authentication Required`.
- Only the listed hosts (exact, case-insensitive or `*.suffix`) are forwarded; disallowed hosts
  get `403` with the same refusal copy used when no proxy path exists.
- Plain HTTP requests have matching `BrokerCredential` headers injected server-side (client
  `Proxy-Authorization` and the overridden header are stripped). HTTPS uses `CONNECT` with the
  same allowlist and DNS pinning; the tunnel is not TLS-terminated, so encrypted payloads are not
  header-injected.
- Hostnames are resolved once through a DNS pinner, private/loopback/link-local/CGNAT answers are
  rejected unless allowed, and the connection goes to the pinned address (DNS rebinding cannot
  redirect a later request).
- The child command runs with a minimal environment whitelist plus `HTTP_PROXY`/`HTTPS_PROXY`/
  `ALL_PROXY` (upper and lower case) and empty `NO_PROXY`; provider/secret environment variables are
  dropped. Credential values never enter the child environment.
- A network-isolated sandbox has no path to the loopback proxy: a `hosts` amendment is refused
  with the existing copy unless `network_shared = true` (or no sandbox is active), in which case the
  command runs through the broker.
- Docker/container exec backends (W5-16) keep `--network none` as the default; when a container
  needs the broker, the exec backend makes the loopback proxy reachable via host networking or a
  host-gateway forward and uses `proxy_url_for`/`proxy_env_for`. One broker/token is owned by one
  run/container and its credentials stay host-side; the container receives only the proxy URL.
