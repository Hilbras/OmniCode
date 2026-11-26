# 03 — Server surface (`@moonshot-ai/kap-server`)

**Author:** subagent (server-routes pass) · **Root:** `packages/kap-server/` (v0.3.2)
Fastify 5 HTTP + `ws` WebSocket over the DI×Scope engine (`agent-core-v2`).

---

## 1. Bootstrap & app wiring

`startServer(opts)` (`src/start.ts:159`):
1. Defaults `127.0.0.1:58627`; `homeDir = resolveKimiHome(...)`.
2. `disableAuth` forced true when `opts.socketPath` set.
3. Instance registry → `<home>/server/instances/<id>.json` (ULID `serverId`, 15s heartbeat, pid liveness).
4. **TLS/bind guard:** `classify(host)` → `loopback|lan|public`; non-loopback without `opts.insecureNoTls` throws.
5. `enableShutdown = loopback || allowRemoteShutdown`; `debugEndpoints = loopback && opts.debugEndpoints`.
6. Logger via `createServerLogger` (pino).
7. Auth: injected `authTokenService`, else `createTokenStore(homeDir)` + `resolvePasswordHash()` → token service; validator `createCredentialValidator(tokenService, opts.rpcToken)`.
8. **Engine instantiation:** `const {app: core} = bootstrap({homeDir, configPath, env, clientIdentity, args:{requestHeaders, skillDirs, displayName, replyStyleGuide, uiCapabilities:[NOTIFY_USER_UI_CAPABILITY]}}, [...logSeed, ...opts.seeds])` — `core` is the DI **Scope** (`RunningServer.core`).
9. Registers `RemoteEnvironmentProviderFactory` + a legacy-ACP binding subscription.
10. `remoteControlManager` wired to `authTokenService.getToken()`.
11. Optional telemetry; `ModelCatalogRefreshScheduler`; `SessionIdleReaper`; warms workspace list + session index.

**Fastify:** `{loggerInstance, disableRequestLogging:true, genReqId: resolveRequestId}`; `requestTimeout=0`; validator/serializer compilers **neutered** (validation done in `preHandler` via zod); `installErrorHandler`.
**Hooks (order):** host check → origin/CORS → auth (bearer) → security headers (non-loopback only).

**Routes registration:** `registerApiV1Routes(app, core, {...})` under prefix `/api/v1`; `registerWsV1`/`registerWsDebug`; `registerHostProxyRoutes`; `GET /openapi.json`, `GET /asyncapi.json`; web assets if `webAssetsDir`.
**Listen:** socketPath → Unix RPC; TCP → `listenWithPortRetry` (EADDRINUSE, port+1, up to 100).
**Close:** close RPC, terminate debug WS, close subscribers/managers, `app.close()`, drain metadata writes / session index / MCP OAuth, `core.dispose()`, drain logs, release registration. `onClose` closes all WS (1001).
**Background loops:** model-catalog refresh, session idle reaper, managed idle exit; `unhandledRejection`/`uncaughtException` log-only.

---

## 2. Route inventory (all under `/api/v1`)

### meta / health
`GET /healthz` (`{ok}`) · `GET /meta` (`metaResponseSchema`) · `GET /kap.md` (built-in spec) · `POST /shutdown` (`?if_idle`).
`/meta` returns: `kimi_agent_protocol_version:'1.0.0'`, `server_version`, `product?`, `capabilities` (websocket/file_upload/fs_query/mcp/tasks/interactions_list/session_wait/agent_close/session_continue), `server_id`, `started_at`, `home_dir`, `open_in_apps`, `dangerous_bypass_auth`, `web_title?`, `experimental_flags`, `features[]`.

### auth / oauth
`GET /auth` · `POST|GET|DELETE /oauth/login` · `POST /oauth/logout` · `GET /oauth/usage|userinfo|region`.

### config
`GET /config` (secrets redacted) · `POST /config` (merge patch; `yolo→defaultPermissionMode='yolo'`; `secondary_model:null`→replace) · `GET /client-configs/{name}` (cloud-controlled, hidden).

### models / providers
`GET /models` · `POST /models/{tail}` (`:set_default`) · `GET|POST /providers` · `PUT|DELETE /providers/{id}` · `POST /providers:action` (`:refresh`,`:refresh_oauth`,`:import_catalog`,`:import_registry`) · `POST /providers/{tail}` (`:refresh`) · `GET /providers/{id}` · `GET /catalog/providers[/{id}]`. Import actions return **HTTP 201**. `providerWireTypeSchema`: `kimi|openai|openai_responses|anthropic|bedrock|google-genai|vertexai`.

### sessions (core)
`POST /sessions` (create) · `GET /sessions/{id}` (`?hosts=include`) · `POST /sessions/{id}/profile` · `POST /sessions/{id}/title/generate` · `POST /sessions/{tail}` (action dispatcher) · `GET /sessions/{id}/warnings`.
Session actions: `fork, compact, undo, cancel, wait (`{session,pending_interactions,timed_out}`), continue, btw, restore, archive, delete, reload, takeover`.
`sessionSchema`: `id, workspace_id, cwd, title, created_at, updated_at, activity(idle|turn|background), pending_interaction(none|approval|question)?, last_turn_outcome?…, archived?, archived_at?, last_prompt?, metadata?, git?{branch,pull_request}, host_id?`.

### sessions list / batch
`GET /sessions` (list/search/paginate; `listSessionsQuerySchema` → flat `{items,total,has_more,next_page_token?,unavailable_hosts?}` or grouped `{groups:[{workspace_id,sessions,total,host_id?}]}`) · `POST /sessions::archive` · `POST /sessions::restore`.
Query: `workspace_id(repeat), archived(false|true|all), has_prompt, busy, activity(repeat), updated_after/before, query, sort(updated_at_desc|…), view(flat|by_workspace), group_page_size, include(git), fields, page_size, page_token, page, before_id, after_id, include_archive, exclude_empty, archived_only, hosts`. Batch ids ≤ 5000.

### conversation / messages
`GET /sessions/{id}/agents/{agentId}/turns` (`?before_ordinal,page_size≤200` → `{turns,has_more}`) · `POST /sessions/{id}/agents/{tail}` (`:close`).

### prompts / steer
`GET /sessions/{id}/prompts` (`{active,queued}`) · `POST /sessions/{id}/prompts` · `POST /sessions/{id}/steer` · `POST /sessions/{id}/prompts::steer` · `POST /sessions/{id}/prompts/{tail}` (`:abort`).
`promptSubmissionSchema`: `content:[messageContent](min1), metadata?, agent_id?, profile?, model?, thinking?, permission_mode?, plan_mode?, swarm_mode?, goal_objective?, goal_control?, disabled_tools?, prompt_id?, skills?`.

### interactions
`GET /sessions/{id}/interactions` · `POST /sessions/{id}/interactions/{id}` (approval/question body).

### fs / files
`POST /sessions/{id}/{tail}` (`fs:<action>`: `list, read, list_many, stat, stat_many, mkdir, search, grep, git_status, git_status:batch, pull_request, pull_request:batch, diff, open, open-in, reveal`) · `POST /workspace/fs::list|search|suggest` · `POST /fs::suggest|mkdir` · `GET /sessions/{id}/fs/*:download` · `GET /fs::browse|home|content` · `POST|GET|DELETE /files[/{id}]` · `GET /sessions/{id}/media/{file_id}` · `GET /sessions/{id}/file-history/changes|content`.

### workspaces / skills / context / env
`GET|POST /workspaces` · `PATCH|DELETE /workspaces/{id}` · `GET|POST /workspaces/{id}/trust`, `POST …/untrust|primary` · `GET /workspaces/project-config-dirs` · `GET /sessions/{id}/skills`, `GET /workspaces/{id}/skills`, `POST /sessions/{id}/skills/{tail}` (`:activate`) · `GET /sessions/{id}/context/summary|items[/{id}]` · `GET /sessions/{id}/environment|environments`.

### search
`POST /search` (`searchMessagesBodySchema` → hits + `index_state{state(building|ready|readonly),…}`; disabled unless `[database] global_search=true` or `KIMI_CODE_GLOBAL_SEARCH=1`).

### ops
`GET /tools` (`?session_id`) · plugins (`GET /plugins[/{tail}]`, `GET /plugins/marketplace`, `POST /plugins`, `POST /plugins/preview`, `POST /plugins/{tail}` `:enable|:disable|:remove`) · capabilities · mcp (`/mcp/servers…`, `/mcp/servers::test|inspect`, `/mcp/auth:{begin,complete,cancel,reset}`, `/mcp/auth-statuses`) · hosts (`/hosts`, `/hosts::test|connect|copy-providers|ssh-hosts`, `PUT|DELETE /hosts/{id}`) · remote-control (`/remote-control`, `/remote-control/devices…`) · `POST /sessions/{id}/rating` · `POST /sessions/{id}/export` (zip).

### Debug (loopback + flag)
`/api/v1/debug/{service}/{method}`, `/debug/session/{id}/{service}/{method}`, `/debug/session/{id}/agent/{id}/{service}/{method}` (generic DI dispatcher; 30s timeout); `/debug/channels`; business-snapshot routes.

### Host proxy (unprefixed)
`ANY /api/v1/hosts/:id/proxy[/…]` — JSONL-RPC HTTP reverse proxy to an SSH host (strips host/origin/referer/auth/cookie, forces host 127.0.0.1; 16MiB body limit). Any matching **WebSocket** is proxied too.

---

## 3. WebSocket surface (v1)

**Paths:** `/api/v1/ws` (v1), `/api/v1/debug/ws` (debug), host-proxy matches.
**Upgrade:** verify host (403) → origin (403) → bearer (`Authorization: Bearer` or `Sec-WebSocket-Protocol: kimi-code.bearer.<token>`; missing → 401).
**Subprotocol:** `WS_BEARER_PROTOCOL_PREFIX='kimi-code.bearer.'`; `selectWsBearerProtocol` echoes the chosen protocol.
**Connection (`WsConnectionV1`):** `id=conn_<ulid>`; registered as a **global** target.
- Inbound limited to `{subscribe,unsubscribe,task.watch,task.unwatch,task.stop,task.background}`; **missing/empty `request_id` closes with 1008**.
- **Heartbeat:** server `{type:'ping'}` every 10s; drop with `1001` after 20s silence.
- **Batching/backpressure:** flush every 16ms or at 64 frames; immediate for control/ping/global; defer >1MiB buffered.
- Response frame `{type:'response',request_id,code,msg?,task?}`; ping `{type:'ping'}`.

**Three frame shapes:**
1. **Control/system** (flat): `subscribe{type,request_id,session_id,agent_ids?}`, `unsubscribe`, `response{type,request_id,code,msg?,task?}`, `ping`/`pong`.
2. **Global events** (immediate to every connection): `session{change created|updated|archived|restored|deleted}`, `workspace`, `config`, `invalidated{models|plugins}`, `event.host.changed`, `event.capability.changed`.
3. **Subscription frames** (carry `session_id`+`agent_id`): `turns`, `turns.removed`, `turns.failed`, `turn.started|ended`, `turn.updated`, `item.started|ended|updated|removed`, `item.delta`, `notice`, `task.list`, `task`, `task.output`, `agent`, `context`, `goal`, `todo`, `interaction`.

**Subscribe flow:** `subscribe` → `response{code:0}` first → per agent `task.list` + `agent`/`context`/`goal`/`todo` snapshots + a `turns` page (latest 10) → live deltas; older pages via REST `…/turns?before_ordinal`. Interactions replayed (unresolved) on subscribe.

**Broadcaster (`sessionEventBroadcaster.ts`, 1079):** per-session `SessionState` with `targets: Map<target, Map<agentId, AgentSubscription>>` + global targets + a serialized `globalQueue`; on subscribe `resumeSessionById`+`ensureMainAgent`, `accepted()`, then agent feeds + conversation feed; agent `ended` releases the feed.

---

## 4. Protocol / schema layer

**Envelope:** success `{code:0,msg:'success',data,request_id}`; error `{code,msg,data:null,request_id,details?}`. **Error HTTP status stays 200** for envelope errors (only middleware failures set a status).
**Error codes** grouped: 40001 validation; 40110–40113 auth; 40401–40421 not-found; 40901–40940 conflict; 41001–41003 expired; 41301–41305 size; 50001–50005 internal; 60001–60002 tool; middleware 40101/42901/40301.
**Request id:** ULID regex `^[0-7][0-9A-HJKMNP-TV-Z]{25}$`; reuses valid `x-request-id` else generates.
**Conversation item wire shapes:** `user_message{prompt_ids[],placement(opener|steer),origin,text,attachments[],skills[]}`, `assistant_message{text}`, `reasoning{text,started_at,duration_ms?}`, `tool_call{name,stage(input|awaiting_approval|executing)?,input?,input_text?,display?,output?,media[],error?,note?,fields?,task_id?,interaction_id?,agent_refs?,started_at,ended_at?}`, `notification{…}`, `system{kind:'compaction'|'fork_boundary',…}`. Turns: header `{turn_id,ordinal,kind(agent|system),status,outcome?,end_reason?,error?,retry?,usage?,steps[]}` + `items[]`.
**Approval:** request `{approval_id,session_id,agent_id,turn_id?,tool_call_id,tool_name,action,tool_input_display,created_at,expires_at}`; response `{decision(approved|rejected|cancelled),scope?(session),feedback?,selected_label?}`; expiry +24h.
**Question:** item `{id,question,header?,body?,options[{id,label,description?}](2–4),multi_select?,allow_other?,other_label?,other_description?}`; answer union `single|multi|other|multi_with_other|skipped`; method `enter|space|number_key|click`; wire ids `q_<i>`/`opt_<i>_<j>`, `allow_other` forced true.
**Interaction wire:** base `{type:'interaction',session_id,agent_id,event_created_at,interaction_id,status(pending|ended),outcome?,ended_at?,tool_call_id?}` + kind-specific request/response.
**Pagination:** sessions `page_token|page|before_id|after_id` (mutually exclusive; mismatch → 40922); page ceilings 100 (ids 10000). Turns `before_ordinal`+`page_size≤200`. Search ≤50. Context `offset`+`limit≤500`.
**Display:** `ToolInputDisplay`/`ToolResultDisplay` discriminated unions (`command|file_io|diff|search|url_fetch|agent_call|skill_call|todo_list|task|…`).

---

## 5. Middleware & security

- **Auth:** bearer on all `/api/**`; bypasses `OPTIONS`, `GET /healthz`, non-`/api` GETs; header redacted to `[redacted]`; 401 `errEnvelope(40101)`; failure limiter.
- **Token store:** `server.token` file, 0600 enforced, refuses group/other-readable; 32 random bytes base64url; cache invalidated on ino/mtime; `KIMI_CODE_PASSWORD` → bcrypt cost 12.
- **Origin/CORS:** allow if origin host == request host, or both loopback, or in `KIMI_CODE_CORS_ORIGINS`; echoes `Access-Control-Allow-Origin/Methods/Headers` + `Vary: Origin`; OPTIONS → 204.
- **Host check:** rejects `Host` unless loopback/`.localhost`/IP/bound-host/`KIMI_CODE_ALLOWED_HOSTS` (`.suffix` wildcards); `KIMI_CODE_DISABLE_HOST_CHECK=1`; also on WS upgrade.
- **Rate limit:** in-memory per-IP auth-failure ban (10/60s → 60s) — non-loopback only.
- **Security headers:** nosniff, no-referrer, strict CSP, optional HSTS — **non-loopback only** (loopback gets none).
- **Bind classify:** `0.0.0.0`/`::`→public, `localhost/127.*/::1`→loopback, RFC1918+169.254→lan, else public. Drives no-TLS refusal + loopback-only gates.
- **defineRoute:** builds `preHandler` zod validators + a draft-7/openapi-3 JSON schema with a unified `oneOf` response; validation errors `{code:40001,…,details:[{path,message}]}`.

---

## 6. Observability / ops

Request logging (`onSend` scrapes envelope `code`, `onResponse` logs method/url/code/responseTime); request-id ULID propagation; error handler (`Error2 CONFIG_INVALID→40001`, `WIRE_VERSION_TOO_LOW→40930`, else 50001; all HTTP 200); error mapping (`KIMI_TO_PROTOCOL` ~45 codes; `PUBLIC_DETAIL_CODES` exposes details for a few); OpenAPI via `@fastify/swagger` + transforms; AsyncAPI from `wsOperations`; instance registry; optional cloud telemetry; `SessionIdleReaper` (30min) + `ManagedIdleExit`; web-assets SPA serving; debug WS.

---

## 7. What a new independent web client must implement

1. Base `/api/v1`; read `GET /meta` for protocol version/capabilities.
2. Parse the envelope; `code!==0` is an error even on HTTP 200; handle 40101/40301/42901/40001/404xx/409xx/413xx.
3. Auth: `Authorization: Bearer <token>` on all `/api/**`; WS via header or `kimi-code.bearer.<token>` subprotocol (accept echoed protocol); handle 401/403 on REST + upgrade.
4. `X-Request-Id` (ULID) correlation.
5. Workspaces + sessions: list (pick one cursor), create, profile, action-suffix (`fork/compact/undo/cancel/wait/archive/delete/restore/…`). `wait` returns `{session,pending_interactions,timed_out}`.
6. Prompting: `POST /prompts`; dedupe by `prompt_id`; `GET /prompts` for `{active,queued}`; `:abort`; `::steer`.
7. Live: WS `/api/v1/ws`, `subscribe {session_id,agent_ids?=['main']}`; expect `response` first, then `turns` + snapshots + `interaction` frames + live deltas; fetch older turns via REST; ping↔pong; reconnect after ~25s silence; `task.watch` with byte `offset` dedupe.
8. Global events arrive with no subscription — filter them.
9. Approvals/questions: `GET /interactions` or the `interaction` frame; respond via `POST …/interactions/{id}`.
10. Config/models/providers CRUD + actions (`import` may be 201).
11. Files: multipart upload, ranged download + media, `fs:<action>`, workspace variants.
12. Search (`POST /search`) honoring `index_state`.
13. Skills/tools/plugins/capabilities/mcp/hosts/remote-control/oauth per §2; respect action-suffix syntax (unknown suffix → `40001 unsupported action`).
14. WS errors: missing `request_id` → close 1008; heartbeat silence → close 1001; missing session → `response.code=40401`.
15. TLS/exposure: non-loopback refuses without `--insecure-no-tls`; loopback has auth unless bypassed and no security headers.
