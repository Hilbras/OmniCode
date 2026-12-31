---
title: Daemon reference
description: Local daemon transports, authentication, admission limits and HTTP API skeleton.
---

# Local daemon

`omnicode web` starts the local daemon (or attaches to the running instance for the same home)
and opens the browser; hidden `omnicode daemon` runs it in the foreground. See the
[CLI reference](cli.md) for flags and the [security model](../architecture/security.md#local-daemon)
for the auth/admission rationale.

## `[daemon]`

| Field | Default | Meaning |
| --- | --- | --- |
| `host` | `127.0.0.1` | Loopback HTTP bind host |
| `port` | `0` | HTTP bind port (`0` = ephemeral) |
| `socket` | `<home>/daemon.sock` | Unix domain socket path (relative resolves under `home`) |
| `allowed_hosts` | `[]` | Extra exact `Host` header values (with port) accepted by admission |
| `allowed_origins` | `[]` | Extra exact `Origin` values accepted by admission/CORS |
| `max_body_bytes` | `2097152` | Maximum request body size in bytes (must be > 0) |
| `rate_limit_per_second` | `50` | Sustained requests/sec per credential key (`0` disables) |
| `rate_limit_burst` | `100` | Token-bucket burst size (`0` disables) |

Loopback names with the bound port (`127.0.0.1`, `localhost`, `[::1]`) and their `http://` origins
are always allowed. The daemon speaks plaintext HTTP and binds loopback by default. Configuration
layers merge non-default `[daemon]` fields; managed policy replaces the section wholesale.

## Files

| Path | Mode | Purpose |
| --- | --- | --- |
| `<home>/daemon.sock` | `0600` | Unix domain socket (default; overridden by `socket`) |
| `<home>/daemon.token` | `0600` | Per-start 64-hex bearer/bootstrap token |
| `<home>/daemon.pid` | `0600` | Running instance JSON `{pid, http, socket?, started_at_ms}` |
| `<home>/daemon.lock` | `0600` | Single-instance `flock` lock |

Clean shutdown removes the socket, pid and per-start token files and releases the lock.

## Auth and grants

Root secrets are the per-start token and optional `OMNICODE_PASSWORD`; both grant `admin`.
`POST /api/v1/auth/exchange` `{token, grant?}` exchanges a root secret for an in-memory session
cookie (`read` or `interactive`, default `interactive`; `admin` is rejected). The cookie is
`omnicode_session=<id>; Path=/; HttpOnly; SameSite=Strict; Max-Age=86400`. Grants are ordered
`read < interactive < admin`; insufficient grant returns `403 forbidden_grant`.

Clients may send `x-omnicode-client-id`, `x-omnicode-client-name`, `x-omnicode-client-version`
and `x-omnicode-client-ui-mode` (`cli|web|desktop|mobile`).

## Admission and envelope

`Host` and `Origin` are exact allowlists (lowercased Host); violations return `403
host_not_allowed` / `origin_not_allowed`. Allowed origins get exact CORS/preflight (`204`,
max-age 600). Request bodies over `max_body_bytes` return `413 body_too_large`; exhausted
per-credential token buckets return `429 rate_limited` with `Retry-After`. `x-request-id` is
echoed when valid (`[A-Za-z0-9._:-]{1,128}`) or generated as 16 hex chars.

Success is `{ok: true, data, request_id}`; errors are
`{ok: false, error: {code, message, details?}, request_id}`.

| Code | HTTP | When |
| --- | --- | --- |
| `unauthorized` | 401 | Missing/invalid credentials |
| `forbidden_grant` | 403 | Credential grant too low |
| `host_not_allowed` | 403 | Exact Host allowlist mismatch |
| `origin_not_allowed` | 403 | Exact Origin allowlist mismatch |
| `rate_limited` | 429 | Token bucket exhausted (with `Retry-After`) |
| `body_too_large` | 413 | Declared or streaming body over limit |
| `invalid_request` | 400 | Bad grant, identity header or content type |
| `invalid_json` | 400 | Malformed JSON body |
| `not_found` | 404 | Unknown route |
| `method_not_allowed` | 405 | Unsupported method |
| `internal` | 500 | Internal failure |

## Routes (0025a)

| Route | Grant | Notes |
| --- | --- | --- |
| `GET /` | public | Bootstrap page; exchanges the `#token=` fragment, never embeds the token |
| `GET /healthz`, `GET /api/v1/health` | public | `{status: "ok", service: "omnicode-daemon"}` |
| `GET /api/v1/version` | read | `{package, protocol, wire}` |
| `GET /api/v1/meta` | read | Version, API flags, home, identity, grant, credential, `started_at_ms` |
| `GET /api/v2/meta` | read | v2 routing skeleton |
| `POST /api/v1/auth/exchange` | public | Root secret → session cookie |
| `GET /api/v1/auth/session` | read | Current identity, grant, credential |
| `POST /api/v1/auth/logout` | interactive | Revoke session and clear cookie |
| `POST /api/v1/shutdown` | admin | `202 {shutting_down: true}`, graceful stop |

Sessions/messages/prompts/WS, contracts, config/provider/FS/terminal routes are planned in
0025b–0025e (`specs/0025-daemon.md`).
