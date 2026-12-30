# Sandbox parity (0031)

Status: **0031a implemented 2026-12-30** (`crates/sandbox`, `crates/config`,
`crates/sdk`, `crates/tools`, `crates/tasks`); **0031b** (macOS Seatbelt, Windows
AppContainer, cross-backend conformance) and **0031c** (egress broker + Docker
egress/ownership) remain planned.

Old reference (behavior only): `packages/Kaos/src/sandbox/*` (`bwrap`, `seatbelt`,
`windows`, `selection`, `availability`, `paths`, `execution`), `packages/Tools/src/os/bash/sandbox.ts`.
Continuation: 0031b/0031c sections below.

## Requirements (0031)

- R1: Landlock builder produces a ruleset; probe distinguishes supported/unsupported kernels;
  selection picks a backend by order; a pinned unavailable backend refuses substitution and surfaces
  typed `SandboxUnavailable`.
- R2: seccomp-bpf filter blocks a denied syscall in an enforced test (Linux, probe-gated); normal
  commands still run.
- R3: Seatbelt profile allows workspace writes, denies outside and network when disabled (text/unit
  tests; macOS integration gated) — **planned 0031b**.
- R4: AppContainer/Job builder + typed unsupported off Windows (unit tests, cfg-gated) — **planned
  0031b**.
- R5: `deny_read_paths` enforced on supporting backends; plain `bwrap` keeps its refusal.
- R6: Egress broker enforces host allowlist, injects keys without exposing them in child env, refuses
  disallowed hosts with the existing copy; DNS pinning unit tests — **planned 0031c**.
- R7: Bash with a sandbox plan still writes the workspace, cannot write the host tempdir, and `/etc`
  stays read-only; extended with landlock/seatbelt coverage.
- R8: Hosts amendment refuses when no proxy path exists; explicit network shared passes — refusal
  exists today; proxy path lands in 0031c.

## 0031a implementation (Linux)

### Backends and composition

| Backend | Enforcement | Notes |
| --- | --- | --- |
| `bwrap` | Bubblewrap namespaces/mounts (existing) | Refuses `deny_read_paths` (cannot subtract a nested path). |
| `landlock` | Landlock fs read/write/exec allow-list + TCP bind/connect denial unless `network_shared` | Direct shell with pre-exec ruleset; no private `/tmp`. |
| `seccomp` | Classic seccomp-bpf deny-list returning `EPERM`, `no_new_privs` | Denied syscalls: ptrace/process_vm_*, mount/umount/pivot_root/chroot, modules/kexec, bpf, userfaultfd, perf_event_open, setns/unshare, keyctl/add_key/request_key, acct/swapon/swapoff/reboot/hostname, open_by_handle_at, etc. Does not isolate filesystem/network. |
| `bwrap+landlock` | Bubblewrap namespaces + Landlock ruleset | Landlock is applied **inside** the sandbox by `omnicode-sandbox-exec` after bwrap mounts namespaces. Applying Landlock before `bwrap` makes its mount propagation (`mount(..., MS_PRIVATE)`) fail with `EPERM` on this kernel. Supports `deny_read_paths`. |

Probes (`probe_linux`): `probe_bwrap`, `probe_landlock` (ABI version syscall), `probe_seccomp`
(`PR_GET_SECCOMP`), `probe_cgroup` (writable v2 root + controllers), helper resolution for
`bwrap+landlock`. Missing facilities are reported as unavailable with reasons; `SandboxProbe`
exposes composed availability and `SandboxError::SandboxUnavailable` is used by builders.

Selection order (`BACKEND_PREFERENCE`): `bwrap`, `bwrap+landlock`, `landlock`, `seccomp`. With
`deny_read_paths`, automatic selection only considers `bwrap+landlock` and `landlock`; an explicit
pin is never substituted, and an unavailable pin reports `preferred-backend-unavailable`.

### Landlock ruleset

- `build_landlock_ruleset(policy, abi)` is pure/lexical: workspace rw (or read-only +
  `write_allowlist`), system paths read-only (exec + read file/dir), safe character devices
  (`/dev/null`, `/dev/zero`, `/dev/full`, `/dev/urandom`, `/dev/random`), and read-only
  `/proc/sys/kernel/overflow{uid,gid}` for bubblewrap's uid mapping. `tmpfs_paths` are not
  allow-listed because Landlock cannot mount a private tmpfs; host `/tmp` stays denied.
- Handled FS bits follow the kernel ABI: v1 base, v2 `REFER`, v3 `TRUNCATE`, v5 `IOCTL_DEV`.
  Network handled bits (`BIND_TCP|CONNECT_TCP`) require ABI v4; otherwise the builder returns
  `SandboxUnavailable`. `share_network` leaves network unhandled.
- `deny_read_paths` are normalized with `paths.rs` (absolute, not `/`, no NUL/newline; escapes and
  unsafe paths are typed errors). At prepare time rules are canonicalized; any allowed directory
  containing a denied path keeps only create/remove/rename rights and non-denied children receive
  explicit rules (file rules use the file-only access mask; symlinks are never followed/granted).
  Missing optional system paths are skipped; missing paths under a denied directory are not granted.
- Enforcement (`PreparedLandlock::apply_raw`) is allocation-free in `pre_exec`: create ruleset
  (8/16-byte attr by ABI), add path-beneath rules, set `no_new_privs`, `restrict_self`.

### seccomp-bpf

- `build_seccomp_filter(arch)` is a pure classic-BPF builder with an architecture check
  (`AUDIT_ARCH_X86_64`/`AUDIT_ARCH_AARCH64`), sorted deny list per arch, and `SECCOMP_RET_ERRNO |
  EPERM` for matches, `SECCOMP_RET_ALLOW` otherwise.
- `PreparedSeccomp::apply_raw` sets `PR_SET_NO_NEW_PRIVS` and installs the filter via
  `prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, sock_fprog)`.

### cgroup v2

- Optional `CgroupLimits { memory_bytes, pids_max }`; `PreparedCgroup` writes `memory.max`,
  `pids.max`, and the child's pid to `cgroup.procs` in `pre_exec` before Landlock.
- Root defaults to `/sys/fs/cgroup`; `OMNICODE_SANDBOX_CGROUP_ROOT` selects a delegated writable
  directory (tests use a fake cgroup directory). Availability requires the controllers and
  writable files; configured limits that cannot be enforced are a `SandboxUnavailable` error
  (auto falls back with a `[sandbox]` reason; required denies).

### Bash/Task wiring

- `TaskSpec.sandbox_launch: Option<SandboxLaunch>`; both `InlineTaskManager::start` and
  `ManagedTask::spawn` install `pre_exec` (Linux) calling `apply_raw`, mapping failure to an
  `io::Error` errno. This covers foreground and background Bash tasks.
- Bash `prepare_command` builds the policy (including `deny_read_paths`/cgroup limits), probes once
  with `probe_linux`, and passes `probe` to `prepare`. Plain `bwrap` plans have no launch; Landlock
  and seccomp plans carry `SandboxLaunch`; `bwrap+landlock` binds the helper at
  `/omnicode-sandbox-exec` and passes a hex-encoded ruleset after bwrap's namespace/mount flags.

### Config

`[sandbox]` adds `deny_read_paths`, `cgroup_memory_mb`, `cgroup_pids_max`; env overrides
`OMNICODE_SANDBOX_DENY_READ_PATHS` (comma-separated),
`OMNICODE_SANDBOX_CGROUP_MEMORY_MB`, `OMNICODE_SANDBOX_CGROUP_PIDS_MAX`. Resolved settings flow
through `SandboxSettings` (SDK `shell_runtime`) into the Bash policy. Helper lookup:
`OMNICODE_SANDBOX_HELPER`, executable directory/ancestors, then `PATH`.

### Tests (0031a)

- `crates/sandbox/tests/linux_builders.rs`: ruleset/ABI matrix, write allowlist, path/escape
  validation, deny-read child expansion (incl. symlink skip), seccomp BPF arch/deny-list shape.
- `crates/sandbox/tests/linux_selection.rs`: probe selection matrix, preview refusal, `prepare`
  plans for all four backends, `deny_read_paths` routing/refusal, direct builders.
- `crates/sandbox/tests/linux_cgroup.rs`: cgroup availability/limits, fake-root pre-exec writes.
- `crates/sandbox/tests/linux_enforced.rs` (probe-gated): Landlock read/write/deny-read,
  Landlock TCP deny/allow, seccomp denied syscalls (`ptrace`/`unshare`) with normal command,
  composed `bwrap+landlock` deny-read/workspace/outside.
- `crates/sandbox/tests/sandbox.rs` (existing bwrap/path/selection cases kept).
- `crates/tools/tests/bash_sandbox.rs`: existing required/auto/hosts/bwrap tests plus Landlock
  workspace/outside/`/etc` and `deny_read_paths` Bash cases.
- `crates/config/src/sandbox.rs`: new config fields resolve.

## Known gaps and limitations

- Landlock network rules cover TCP bind/connect only (kernel Landlock API); UDP is not restricted
  by `landlock`/`bwrap+landlock` (bwrap's net namespace denies all network in `bwrap`).
- `landlock`/`bwrap+landlock` do not create a private `/tmp`; `tmpfs_paths` are ignored by the
  Landlock plan rather than exposing host `/tmp`. `bwrap` still mounts private tmpfs.
- With `deny_read_paths`, files newly created at the directory level containing a denied path are
  not readable (the parent keeps only create/remove rights); existing allowed children are.
  Symlinks inside allowed roots are not granted child rules (avoids following a link outside).
- cgroup limits require a writable/delegated cgroup v2 root; common unprivileged hosts report
  unavailable. `bwrap+landlock` requires `omnicode-sandbox-exec` (built by the workspace, found
  beside the current executable/ancestors or `PATH`, or via `OMNICODE_SANDBOX_HELPER`); if absent
  the composed backend probes unavailable and auto selection falls to `landlock`.
- 0031b (macOS Seatbelt profile + `sandbox-exec` probe, Windows AppContainer/Job, cross-backend
  conformance suite) and 0031c (egress broker host allowlist/credential injection/DNS pinning +
  Docker egress/ownership) are not implemented yet. The exec-policy `hosts` amendment remains
  fail-closed (refused) until 0031c.
