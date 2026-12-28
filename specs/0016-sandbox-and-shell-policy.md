# Sandbox and shell policy

Status: implemented 2026-12-25 (`crates/sandbox`, `crates/shell-policy`,
`crates/config`, `crates/tools`, `crates/agent`, `crates/sdk`).

Old reference: `packages/Kaos/src/sandbox/*` (`types`, `paths`, `bwrap`,
`availability`, `selection`, `execution`, `shell-policy`),
`packages/Tools/src/os/bash/sandbox.ts` + `bashTool.ts` (sandbox seam),
`packages/engine/src/agent/permissionPolicy/policies/dangerous-command-ask.ts`,
`packages/engine/src/agent/permissionPolicy/execPolicy/*` (`execPolicy`,
`execPolicyLoader`, `configSection`),
`packages/engine/src/agent/permissionPolicy/policies/exec-policy-rule.ts`,
`packages/engine/src/agent/permissionPolicy/commandCanonicalization.ts`.

## Sandbox crate (`crates/sandbox`)

- S1. `types.rs`: `SandboxMode` (`off` | `auto` | `required`), `SandboxPolicy`
  (workspace, cwd, `share_network`, `system_paths`, `tmpfs_paths`,
  `write_allowlist`), `SandboxPlan` (backend, command, args, cwd),
  `SandboxAvailability`, `SandboxSelection`, `SandboxPreparation`
  (`Sandbox` | `Direct { reason }` | `Denied { message }`), typed
  `SandboxError` (`EmptyCommand`, `InvalidRequest`, `PathEscape`,
  `UnsupportedOperation`). Old copy kept verbatim:
  `sandbox_required_denial_message`, `host_restriction_denial_message`.
- S2. `paths.rs`: lexical normalization, `normalize_sandbox_root` (absolute,
  not `/`, no NUL/newline), `normalize_mount_path`, `is_contained`,
  `resolve_sandbox_path` (rejects escapes), `resolve_plan_paths`.
- S3. `bwrap.rs`: `build_bwrap_args` — `--die-with-parent --new-session
  --unshare-user --unshare-uts --unshare-pid --unshare-ipc [--unshare-net]
  --proc /proc --dev /dev`, system paths `--ro-bind-try`, **tmpfs paths before
  the workspace bind** (so a workspace under `/tmp` stays visible — the old
  tree's order broke that case), workspace `--bind` (or `--ro-bind` +
  `--bind-try` per `write_allowlist` with escape check), `--chdir <cwd> --`.
  `build_bwrap_plan` wraps `shell_path -c <command_line>`.
- S4. `probe.rs`: `probe_bwrap` — `bwrap --version` then
  `bwrap --unshare-all --ro-bind / / -- /bin/true`, 5 s timeout, typed reason
  on failure, version parsed.
- S5. `selection.rs`: `select_backend` — bwrap preference; a `preferred`
  pin never substitutes another backend and reports
  `preferred-backend-unavailable`.
- S6. `settings.rs`: `SandboxSettings { mode, backend, network_shared,
  write_roots }` — plain data handed to the Bash tool.
- S7. `lib.rs`: env helpers (`OMNICODE_SANDBOX_MODE`, `_BACKEND`, `_NETWORK`,
  `_WRITE_ROOTS`), `prepare(mode, policy, availability, preferred,
  network_shared, write_roots, command_line, shell_path, allowed_hosts)`:
  a `hosts`-restricted command is always denied; `off` → direct; unavailable
  in `auto` → direct with reason; unavailable in `required` → denied; plan
  build error falls back (auto) or denies (required).

## Shell policy crate (`crates/shell-policy`)

- P1. `grammar.rs` + `build.rs`: vendored tree-sitter-bash grammar
  (`vendor/tree-sitter-bash/src/parser.c` + `scanner.c`, ABI 15) compiled via
  `cc`, bound with `tree-sitter 0.27.2` + `tree-sitter-language 0.1.9`.
- P2. `parse.rs`: bounded parse (`timeout_ms` 500, `max_nodes` 10 000) with a
  progress-callback timeout → `ParseResult::Ok { has_error, commands }` or
  `Aborted`; `ParsedCommand` (name node + children) and `ParsedNode`
  snapshots; `is_simple_invocation`.
- P3. `dangerous.rs`: `analyze_command_line` → `DangerousVerdict::Dangerous
  (name)` | `Unanalyzable` | `None`. Ports the old guard: simple dangerous
  commands (`shutdown`, `reboot`, `halt`, `poweroff`, `mkfs*`, `wipefs`,
  `bcdedit`, `diskpart`, `format`, `*-computer`), `init`/`telinit` 0/6,
  `systemctl poweroff|reboot|halt|kexec`, `dd of=/dev/<unsafe>`, `rm -rf`
  outside `/tmp`/`/temp` (safe temp operands allowed, `--` handling), wrappers
  (`sudo`/`doas` value options, `env`/`command`/`exec`/`nohup`/`builtin`/
  `nice`), nested shells (`sh|bash|dash|zsh|ksh|ash -c`, depth 4), `eval`,
  `busybox`, and `literal_text` (`word`/`number`/`raw_string`/`string`,
  unsafe operands `$ \` * ? [ ] ~` → unanalyzable, backslash unescape).
- P4. `canonical.rs`: `canonical_command_tokens`, `canonicalize_command`
  (simple / shell-wrapper / opaque with `opaque:<hash>`), safe env prefix
  (`CI`, `NODE_ENV`, `NO_COLOR`, `FORCE_COLOR`, `TERM`, `LANG`, `LC_*`),
  shell-wrapper unwrapping (`bash -c` / `-lc`), token quoting.
- P5. `exec_policy.rs`: data-only JSON policy (`version: 1`, `rules`, `opaque`
  default `forbidden`), decisions `allow | prompt | prompt-user | forbidden`,
  `prefix` (string or tokens), `alternatives`, `sticky`, `hosts` (allow-only,
  non-empty, canonicalized), `examples` validated at load (must match; must not
  be shadowed), `load_exec_policy` with path-carrying `ExecPolicyLoadError`,
  `match_exec_policy` (specificity: alternatives 1000+len, longer prefix wins,
  sticky wins ties, default `prompt-user`; metacharacters/unbalanced quotes →
  opaque decision), `read_exec_policy_file`, `resolve_exec_policy_path`
  (operator space only: `~` → OS home, relative → Omnicode home, never the
  workspace), `exec_policy_allowed_hosts_from_metadata`.
- P6. `lib.rs`: `dangerous_guard_enabled(env)` (`OMNICODE_DANGEROUS_COMMAND_GUARD`,
  default true; `false` disables).

## Config (`crates/config`)

- C1. `SandboxSection` moved to `crates/config/src/sandbox.rs` with new
  fields: `mode` (`off|auto|required`, default from `enabled`), `backend`,
  `network_shared`, `write_roots`; `resolve()` applies `OMNICODE_SANDBOX_*`
  env overrides (env wins; `net_allow` non-empty implies shared network).
- C2. `PermissionsSection` gains `dangerous_command_guard: Option<bool>` and
  `exec_policy: Option<String>`; both merge through layers (managed wins).

## Tool + agent wiring

- A1. `ToolContext` gains `sandbox: Option<Arc<SandboxSettings>>` and
  `allowed_hosts: Option<Vec<String>>`; `with_sandbox` builder.
- A2. `Bash` tool: a `hosts` amendment refuses the command
  (`host_restriction_denial_message`); when `sandbox` is enabled it probes
  bwrap and prepares a plan — `Sandbox` runs `bwrap ...`, `Direct` runs
  `/bin/bash -c` with the old `[sandbox] <reason>` line prepended, `Denied`
  returns the refusal as an error result. Sandbox off / unset keeps the
  direct path unchanged.
- A3. `crates/agent/src/shell.rs`: `ShellPolicy { exec, dangerous_guard,
  sandbox, shell_path }` with two passes:
  - `verdict(mode, command)` — dangerous guard first: `Dangerous` asks in
    every mode including yolo; `Unanalyzable` asks outside yolo; then exec
    policy: `forbidden` denies (with the old "Do not retry" copy), `allow`
    approves (a `hosts` amendment denies), `prompt`/`prompt-user` yield.
  - `prompt(command)` — `prompt`/`prompt-user` ask, run after session
    approvals so an exact-command session approval satisfies them.
- A4. `turn_admit.rs` chain order: deny rules → `decide_call` (hard-deny,
  path policy, base mode) → **shell verdict pass** (before session approvals,
  so a session approval never exempts a dangerous command or forbidden rule)
  → session approval → **shell prompt pass** (skipped when the exact command
  is already session-approved) → approval prompt.
- A5. `AgentConfig.shell_policy: Option<ShellPolicy>`; `turn_facts` passes
  `sandbox` into `ToolContext`.
- A6. `crates/sdk/src/shell_runtime.rs::shell_policy_for(config, home)`:
  resolves the guard toggle, loads the exec-policy file relative to the
  Omnicode home (broken/missing file → `SdkError::config`, fail-closed),
  resolves sandbox settings; wired in `run_prompt` before `run_turn`.

## Tests

- `crates/sandbox/tests/sandbox.rs` (11): bwrap argv shape (namespaces,
  ro system paths, tmpfs-before-bind, workspace rw, chdir), shared network,
  write allowlist + escape rejection, unsafe args/roots, cwd containment,
  bash -c plan, selection + pinned backend refusal, prepare outcomes
  (direct/sandbox/denied/hosts), host probe, default system paths.
- `crates/shell-policy/tests/dangerous.rs` (6): the old dangerous-command
  table (simple commands, wrappers, nested shells/eval, `rm -rf` variants +
  safe temp, benign commands, unanalyzable).
- `crates/shell-policy/tests/exec_policy.rs` (14): malformed files, hosts
  amendment validation, shadowed examples, prefix/alternative matching,
  specificity, sticky ties, opaque commands, case folding, default
  prompt-user, hosts on matched rule, metadata reader, file loading, path
  resolution against home.
- `crates/shell-policy/tests/canonical.rs` (4): tokenization, env prefixes,
  shell wrappers, opaque markers, quoted tokens.
- `crates/agent/tests/shell_policy.rs` (8): dangerous asks in yolo, `rm -rf`
  temp vs non-temp, unanalyzable auto vs yolo, exec-policy forbidden in yolo,
  allow runs without asking, prompt + session approval reuse, hosts amendment
  refusal, guard disabled.
- `crates/sdk/tests/shell_runtime.rs` (5): defaults, guard off, exec-policy
  file relative to home, broken file fails closed, sandbox mode/backend/
  write_roots/disabled.
- `crates/tools/tests/bash_sandbox.rs` (4): required refuses with a pinned
  unavailable backend, auto falls back with the `[sandbox]` note, hosts
  amendment refuses, sandboxed run writes inside the workspace and cannot
  write outside (host tempdir invisible; `/etc` read-only).
- `crates/config/src/sandbox.rs` (4 unit): defaults, disabled→off, explicit
  mode/fields, net_allow implies shared network.

## Not carried over

- macOS Seatbelt and Windows AppContainer backends (old `seatbelt.ts`,
  `windows.ts`) — Linux-only here; the old landlock backend was a reserved
  stub and is not wired (a pin on it reports `preferred-backend-unavailable`).
- `denyReadPaths` — bwrap cannot express read denial for bound paths (old
  tree refused it the same way).
- Landlock/seccomp syscall enforcement remains a follow-up; the bubblewrap
  backend covers namespace + mount isolation now.
