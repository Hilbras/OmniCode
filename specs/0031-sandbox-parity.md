# Sandbox parity (0031)

Status: **0031a implemented 2026-12-30** (`crates/sandbox`, `crates/config`,
`crates/sdk`, `crates/tools`, `crates/tasks`), **0031b implemented 2026-12-30**
(`crates/sandbox` Seatbelt profile/plan + probe, Windows AppContainer/Job Object
builder + probe, selection/probe integration, cross-backend conformance suite), and
**0031c implemented 2026-12-30** (`crates/egress` local broker + DNS pinning,
`crates/tools` Bash proxy env/child-env sanitization, `crates/agent` host resolver
and hosts gate, Docker egress/ownership semantics). Spec 0031 is complete.

Old reference (behavior only): `packages/Kaos/src/sandbox/*` (`bwrap`, `seatbelt`,
`windows`, `selection`, `availability`, `paths`, `execution`), `packages/Tools/src/os/bash/sandbox.ts`.

## Requirements (0031)

- R1: Landlock builder produces a ruleset; probe distinguishes supported/unsupported kernels;
  selection picks a backend by order; a pinned unavailable backend refuses substitution and surfaces
  typed `SandboxUnavailable`.
- R2: seccomp-bpf filter blocks a denied syscall in an enforced test (Linux, probe-gated); normal
  commands still run.
- R3: Seatbelt profile allows workspace writes, denies outside and network when disabled (text/unit
  tests; macOS integration gated) — **implemented 0031b**.
- R4: AppContainer/Job builder + typed unsupported off Windows (unit tests, cfg-gated) — **implemented
  0031b**.
- R5: `deny_read_paths` enforced on supporting backends; plain `bwrap` keeps its refusal.
- R6: Egress broker enforces host allowlist, injects keys without exposing them in child env, refuses
  disallowed hosts with the existing copy; DNS pinning unit tests — **implemented 0031c**.
- R7: Bash with a sandbox plan still writes the workspace, cannot write the host tempdir, and `/etc`
  stays read-only; extended with landlock/seatbelt coverage.
- R8: Hosts amendment refuses when no proxy path exists; explicit network shared passes —
  **implemented 0031c** (network-isolated sandbox has no proxy path; shared/unconfigured network does).

## 0031a implementation (Linux)

### Backends and composition

| Backend | Enforcement | Notes |
| --- | --- | --- |
| `bwrap` | Bubblewrap namespaces/mounts (existing) | Refuses `deny_read_paths` (cannot subtract a nested path). |
| `landlock` | Landlock fs read/write/exec allow-list + TCP bind/connect denial unless `network_shared` | Direct shell with pre-exec ruleset; no private `/tmp`. |
| `seccomp` | Classic seccomp-bpf deny-list returning `EPERM`, `no_new_privs` | Denied syscalls: ptrace/process_vm_*, mount/umount/pivot_root/chroot, modules/kexec, bpf, userfaultfd, perf_event_open, setns/unshare, keyctl/add_key/request_key, acct/swapon/swapoff/reboot/hostname, open_by_handle_at, etc. Does not isolate filesystem/network. |
| `bwrap+landlock` | Bubblewrap namespaces + Landlock ruleset | Landlock is applied **inside** the sandbox by `omnicode-sandbox-exec` after bwrap mounts namespaces. Applying Landlock before `bwrap` makes its mount propagation (`mount(..., MS_PRIVATE)`) fail with `EPERM` on this kernel. Supports `deny_read_paths`. |

Probes (`probe_all`, with `probe_linux` as a backwards-compatible alias): `probe_bwrap`,
`probe_landlock` (ABI version syscall), `probe_seccomp` (`PR_GET_SECCOMP`), `probe_cgroup`
(writable v2 root + controllers), helper resolution for `bwrap+landlock`, plus the platform
`probe_seatbelt`/`probe_sandbox_exec` and `probe_appcontainer` (0031b). Missing facilities are
reported as unavailable with reasons; `SandboxProbe` exposes composed availability and
`SandboxError::SandboxUnavailable` is used by builders.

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

## 0031b implementation (macOS Seatbelt + Windows AppContainer + conformance)

### macOS Seatbelt (`crates/sandbox/src/seatbelt.rs`)

- `build_seatbelt_profile(policy)` is a pure SBPL builder: `(version 1)` + `(deny default)`,
  process/signal/sysctl/mach-lookup/metadata allowances, read-only system paths (policy
  `system_paths` plus macOS bases `/System`, `/Library`, `/private/etc`, `/private/var/db`,
  `/dev`), tmpfs writable (`/tmp` and `/private/tmp`), workspace read/write (or read-only plus
  `write_allowlist`), `(deny network*)` by default or `(allow network*)` when `share_network`,
  and trailing `(deny file-read* (subpath ...))` rules for sorted/deduped `deny_read_paths`.
- Paths are normalized via `paths.rs` (absolute, not `/`, no NUL/newline); profile paths reject
  quotes, backslashes and control characters to prevent SBPL injection. Write-allowlist escapes
  return `PathEscape`.
- `build_seatbelt_plan` produces `sandbox-exec -p <profile> <shell> -c <command>` as a
  `SandboxPlan` (`backend = "seatbelt"`). The pure builder is testable on every host.
- `probe_seatbelt`/`probe_sandbox_exec` probes `sandbox-exec` (`-p` minimal profile + `/usr/bin/true`,
  timeout) on macOS and reports typed unavailable on other OSes. `ensure_seatbelt_supported`
  returns `SandboxError::UnsupportedOperation` off macOS. A probe-gated macOS integration test
  (`#[cfg(target_os = "macos")]`) verifies workspace writes, outside denial, and `deny_read_paths`.

### Windows AppContainer + Job Object (`crates/sandbox/src/windows.rs`)

- Pure `AppContainerPlan` records container name (`OmniCode.Sandbox`), capability list
  (`internetClient` only when `share_network`), shell command/args/cwd, normalized workspace,
  workspace-writable flag + write allowlist, system/tmpfs paths, sorted/deduped `deny_read_paths`,
  and `WindowsJobLimits` mapped from `CgroupLimits` (`memory_bytes`, `pids_max` → clamped
  `active_processes`).
- Path handling accepts POSIX absolute paths (cross-host conformance) and Windows drive/UNC paths
  with lexical `.`/`..` normalization, case-insensitive containment, root rejection and
  `PathEscape` on traversal/write-allowlist escape. `build_appcontainer_sandbox_plan` wraps the
  pure plan in `SandboxPlan` (`backend = "appcontainer"`, `windows = Some(...)`).
- `probe_appcontainer` checks for `userenv.dll` AppContainer exports and `kernel32.dll` Job Object
  exports on Windows; off Windows it reports typed unavailable. `ensure_appcontainer_supported`
  returns `SandboxError::UnsupportedOperation` off Windows and `SandboxUnavailable` when the APIs
  are missing. `SandboxProbe`/selection include `seatbelt` and `appcontainer` (order appends them
  after Linux backends; non-native OS probes are unavailable so the native backend is chosen).
- `prepare` builds seatbelt plans on any host; `appcontainer` plans are produced by the pure
  builder/conformance, and on Windows `prepare` refuses with a typed error until AppContainer
  process/ACL/Job application is wired into the task launcher (no silent unsandboxed run).

### Cross-backend conformance (`crates/sandbox/tests/conformance.rs`)

Exercises the same cases across `bwrap`, `landlock`, `seccomp`, `seatbelt`, `appcontainer` (and
`bwrap+landlock` for deny-read when the helper exists): invalid inputs (`EmptyCommand`,
`InvalidRequest` for relative shell, `PathEscape` for cwd), shell wrapping + cwd, workspace/tmp
and network reflection, write-allowlist containment/escape, `deny_read_paths` support/refusal
matrix, selection/prepare of platform plans, and capability/probe shape.

### Tests (0031b)

- `crates/sandbox/tests/seatbelt.rs` (6 on Linux): default profile, network/write-allowlist
  switches, deny-read ordering/dedupe, unsafe path rejection, `sandbox-exec` plan shape, typed
  unsupported off macOS, plus the cfg-gated macOS integration test.
- `crates/sandbox/tests/windows.rs` (5 on Linux): defaults/capabilities, write allowlist + Job
  limit mapping, deny-read/validation, Windows drive/UNC path containment/escapes, typed
  unsupported off Windows, cfg-gated Windows probe test.
- `crates/sandbox/tests/conformance.rs` (6): cross-backend harness above.
- `crates/sandbox/tests/linux_selection.rs`: fake probe now includes `seatbelt`/`appcontainer`
  fields and verifies platform backends join selection and read-denial routing.

## 0031c implementation (egress broker + Docker egress/ownership)

### Egress broker (`crates/egress/src/{broker.rs,broker_server.rs,broker_request.rs,broker_http.rs,dns.rs}`)

- `RunningBroker::start(BrokerConfig)` binds a loopback-only ephemeral port and runs a
  thread-per-connection forward proxy. `RunningBroker::start_on` refuses non-loopback addresses.
- **Per-run auth**: a 128-bit random token (`getrandom`) is embedded in the proxy URL
  (`http://omnicode:<hex>@127.0.0.1:<port>`); every request must present
  `Proxy-Authorization: Basic base64(omnicode:<token>)` (Bearer token accepted as an alias).
  Missing/wrong auth returns `407` with `Proxy-Authenticate: Basic realm="omnicode"`; tokens are
  redacted in `Debug` output.
- **Host allowlist**: exact case-insensitive hosts, trailing-dot normalization and `*.suffix`
  wildcards (`host_allowed`). Plain HTTP absolute-URI requests and HTTPS `CONNECT host:port` both
  enforce the allowlist; disallowed hosts get `403` with the allowed hosts and the exact old
  `host_restriction_denial_copy` (mirrors `omnicode_sandbox::host_restriction_denial_message`).
- **Credential injection**: `BrokerCredential { host, header, value }` rules inject/replace headers
  server-side for matching hosts on forwarded plain HTTP requests; client `Authorization` for that
  header and `Proxy-Authorization` are stripped before upstream. Values are redacted in `Debug`
  and never placed in the proxy URL or child env.
- **HTTP forwarding**: origin-form rewrite, hop-by-hop header stripping, `Host`/`Content-Length`
  normalization, request body cap (`max_body_bytes`, default 8 MiB, `413` over cap; chunked
  request bodies return `501`), raw upstream response forwarding with `Connection: close`.
- **CONNECT tunneling**: allowlist + DNS pinning, then raw bidirectional byte tunnel (no TLS
  termination, so encrypted tunnel payloads are not header-injected).
- **DNS pinning**: `DnsPinner` resolves each host once through an injectable `HostResolver`
  (`SystemResolver` via `ToSocketAddrs` today; hickory-dns can implement the trait), rejects
  private/loopback/link-local/CGNAT/IPv4-mapped results unless `allow_private_network`, caches the
  pinned addresses for the broker lifetime (rebinding answers are never consulted), and connects
  directly to the pinned `SocketAddr`. Literal IPs skip DNS and use the same private check.
- **Child env**: `RunningBroker::proxy_env()` emits upper/lower `HTTP_PROXY`/`HTTPS_PROXY`/
  `ALL_PROXY` + `NO_PROXY`; `child_env_with_proxy` keeps only a minimal safe whitelist (`PATH`,
  `HOME`, `TERM`, locale, `TMPDIR`, …) plus those proxy vars, so provider/secret env vars are
  not exposed. `RunningBroker::proxy_url_for(host)`/`proxy_env_for(host)` are the hooks for an
  exec backend that needs a gateway hostname instead of loopback.

### Hosts amendment + Bash wiring

- `ShellPolicy::allowed_hosts_for(command)` returns the matched allow rule's `hosts`;
  `ShellPolicy::proxy_path_available()` is true when no sandbox is active or the sandbox settings
  explicitly enable `network_shared`. `verdict` returns `Allow` when a proxy path exists and keeps
  the old `host_restriction_denial_message` refusal when the sandbox network is isolated.
- `AgentConfig.egress_credentials` / `ToolContext.egress_credentials` carry credential injection
  rules; `turn_facts` installs an `AllowedHostsResolver` from the shell policy and passes
  credentials to tool contexts.
- Bash `prepare_command` resolves per-command hosts (explicit `allowed_hosts` or resolver), refuses
  with the old copy if a network-isolated sandbox or broker startup failure leaves no proxy path,
  starts a per-run broker (credentials from context; private literals in the allowlist enable local
  upstream resolution), builds the sanitized proxy env, and passes `keep_alive` through
  `TaskSpec` so the broker lives until the foreground/background process exits. Both task spawners
  apply `TaskSpec.env` (clear + set) and hold `keep_alive` in the wait thread.
- The sandbox plan runs with `network_shared` set as configured, so `bwrap`/`landlock`/`seatbelt`
  can reach the loopback proxy only when the operator explicitly shares the network; otherwise the
  hosts amendment refuses (R8).

### Tests (0031c)

- `crates/egress/tests/broker.rs` (6): proxy auth 407, mock upstream allow/injection/POST body,
  host-specific credentials and redaction, disallowed host 403 with old copy, CONNECT tunnel
  allow/deny, private DNS refusal + 413, config validation/loopback-only binding.
- `crates/egress/tests/dns_pin.rs` (4): resolve-once/rebinding cache, private resolution
  refusal/allow, literal IP checks/unresolved/empty, host normalization.
- `crates/tools/tests/bash_broker.rs` (2): child env has proxy vars and no secret env names/values;
  end-to-end curl through Bash/broker to a mock upstream verifies allow, header injection, and
  disallowed-host refusal.
- `crates/tools/tests/bash_sandbox.rs`: hosts amendment refusal without proxy path (network-
  isolated sandbox) and broker proxy path when available.
- `crates/agent/tests/shell_policy.rs`: hosts amendment refuses without proxy path and passes with
  explicit `network_shared = true` (Bash runs through broker).

### Docker egress/ownership semantics (hook for W5-16 exec backend)

- Sandboxes without host networking (e.g. Docker `--network none`) are the default and match
  `network_shared = false`: no network, no broker path, host-limited commands refuse.
- To use the broker with a container, the Docker exec backend (W5-16) must make the loopback
  listener reachable from the container (host network, or bridge + host-gateway/port-forward) and
  call `proxy_env_for(gateway_host)`/`proxy_url_for(gateway_host)`. The broker itself stays
  loopback-only; W5-16 owns the gateway forward and must not bind it publicly without its own ACL.
- Ownership: one broker + random token per run/command; the token is injected only into that
  child's env (`TaskSpec.env` + `keep_alive` lifetime), never into the container environment of
  other runs or into image/config files. Credentials stay host-side in the broker process and are
  injected after allowlist/DNS checks; the container receives only the proxy URL and token.
- `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY` (upper+lower) are set; `NO_PROXY`/`no_proxy` are empty so
  container tools must use the proxy for every host; the allowlist is the only egress policy.
- Container lifecycle owns broker teardown via `keep_alive` (broker stops when the exec'd process
  exits); W5-16 must pass `RunningBroker` into its run scope and call `proxy_url_for` only for
  that container's gateway address.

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
- Seatbelt uses Apple's `sandbox-exec`/SBPL (deprecated by Apple but still present on macOS);
  profile generation and policy validation run everywhere, while enforcement/probe are macOS-only
  and probe-gated. Seatbelt has no private `/tmp` namespace; `tmpfs_paths` are host paths made
  writable in the profile.
- Windows AppContainer/Job is implemented as a pure builder + capability probe; applying
  AppContainer ACLs, `CreateProcess` with `SECURITY_CAPABILITIES`, and Job Object assignment is not
  yet wired into the task launcher (`prepare` refuses on Windows rather than running unsandboxed),
  and `deny_read_paths` is recorded in `AppContainerPlan` for the future ACL application.
- Egress broker credential injection applies to forwarded plain HTTP requests; HTTPS `CONNECT`
  tunnels are allowlisted and DNS-pinned but not TLS-terminated, so encrypted payloads are not
  header-injected. DNS pinning uses the injectable `HostResolver` trait with the OS resolver
  (`SystemResolver`); a hickory-dns resolver can be plugged in without changing broker code.
  Request bodies must use `Content-Length` (chunked request bodies return 501). The broker binds
  loopback only; Docker's W5-16 exec backend must arrange container reachability (host network or
  gateway forward) as documented above.
- Exec-policy `hosts` rules are only enforced when a proxy path exists (no sandbox, explicit
  `network_shared = true`, or broker startup); otherwise the existing fail-closed refusal copy is
  returned.
