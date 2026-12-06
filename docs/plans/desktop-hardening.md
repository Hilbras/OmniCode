# Desktop hardening

> **Status:** applied · **Date:** 2026-12-06 · **Surfaces:** `apps/omnicode-desktop`, `apps/omnicode-web`

Scope: Electron shell, preload bridge, `app://` protocol, provider fetch, update feed.

## Threat model

The desktop app is a local agent runtime. Its renderer displays model output, tool output,
and session content, and it holds a loopback API token. The interesting attacker is not a
remote web page — navigation is blocked and external links leave for the OS browser — but:

1. **Content that reaches renderer script.** A markdown or tool-output path that injects
   HTML turns into credential theft (the token is stored for 7 days) and access to every
   preload method.
2. **A local process with the same user.** It can invoke the app binary, set environment
   variables, and attach tooling.
3. **The update feed.** Whoever controls it controls future code execution.

Out of scope: privilege escalation across OS users, a compromised release account, and
malicious extensions (none are loaded).

## Controls now in place

- Renderer is sandboxed with context isolation; Node integration is off; webviews are off;
  drag-and-drop navigation is off; dialogs are not scriptable.
- `will-navigate` and `will-attach-webview` are enforced twice: per window and globally via
  `web-contents-created`.
- `app://` responses carry a CSP (`default-src 'none'`, `script-src 'self'`,
  `connect-src` limited to self plus loopback http/ws, no `object-src`, no `base-uri`).
- Permissions are denied by default; only `notifications` and `clipboard-sanitized-write`
  are granted.
- The API token travels in the URL hash, never a query, and is rejected by the server on
  non-loopback binds without an explicit token.
- `fetchProviderModels` allows `http:` only to loopback, refuses link-local and metadata
  addresses, strips ambient-credential headers, follows at most one same-origin redirect,
  and caps the body at 5 MB.
- Update feeds require TLS unless the host is loopback.
- Renderer log lines are redacted before they reach stdout.
- Packaged fuses: `RunAsNode` off, `EnableNodeCliInspectArguments` off,
  `EnableNodeOptionsEnvironmentVariable` off, `OnlyLoadAppFromAsar` on, cookie encryption
  on, `GrantFileProtocolExtraPrivileges` off; `EnableEmbeddedAsarIntegrityValidation` on
  macOS.

## Verification

```bash
pnpm --filter @hilbras/omnicode-desktop test
pnpm --filter @hilbras/omnicode-desktop typecheck
pnpm dist:desktop
pnpm --filter @hilbras/omnicode-desktop check:fuses   # must PASS
```

`check:fuses` runs the packaged binary with `ELECTRON_RUN_AS_NODE=1` and fails if the probe
executes. It caught the pre-hardening state on the existing artifact.

## Decisions and residual risk

- **CSP `connect-src` must include loopback.** The renderer talks to the in-process server
  directly; removing those entries breaks the app. Keep them scoped to `http://127.0.0.1:*`
  and `ws://127.0.0.1:*`, never a wildcard.
- **`img-src` excludes remote hosts.** Remote avatars or markdown images will not load.
  Deliberate: remote images are a tracking and exfiltration channel. Extend only with a
  documented reason.
- **Token lifetime is 7 days in storage.** A per-launch in-memory token would shrink the
  blast radius of any future renderer injection, but it lives in shared `app-core` auth and
  needs a product decision about restarts. Recorded, not changed.
- **No CSP regression test yet.** The header is set in the protocol handler, which imports
  Electron and cannot be unit-tested without a seam.
- **ASAR integrity is macOS-only** and was not exercised on this host.
