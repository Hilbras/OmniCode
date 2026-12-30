# 0029 — Providers & auth: managed account device flow, token store, providers

Status: **0029a and 0029b implemented 2026-12-30** — `crates/auth` (region
endpoints, OAuth 2.0 device flow glue, 0600 atomic token store, managed account
provisioning/API-key login/logout, userinfo/usage), egress form POST support,
SDK managed-provider bearer resolution, CLI `login`/`logout`, TUI
`/login`/`/logout`; plus Vertex AI wire, `OMNICODE_MODEL_*` env provider,
`[models.<alias>]` overrides, custom headers, endpoint admission, per-wire
conformance fixtures and reasoning replay across wires (W2-13).

## Requirements

### 0029a — `crates/auth`: OAuth device flow, token store, managed account, login/logout

- R1. Device flow (`crates/auth/src/device.rs`, `flow.rs`): RFC 8628 against
  `{oauth_host}/api/oauth/device_authorization` and `/api/oauth/token` with
  form-encoded bodies and `client_id`; parses `user_code`, `device_code`,
  `verification_uri`, `verification_uri_complete` (required), `expires_in`,
  `interval` (min 1s). Polling maps `authorization_pending`/`slow_down` to
  pending, `expired_token` to `DeviceCodeExpired`, `access_denied` to
  `AccessDenied`, 5xx to `OAuth`, and success to a token bundle
  (`access_token`/`refresh_token` required, positive `expires_in`, computed
  `expires_at`). `slow_down` permanently adds 5s to the interval
  (`next_interval`); pending waits on the interval. `login_with_device` drives
  request → `on_device_code` callback → poll → store, with a local timeout
  (`DeviceCodeTimeout`, default 15 min), cancellation handle (`AuthCancel` →
  `Cancelled`, waking sleeps/requests promptly) and no network for
  pre-cancelled/zero-timeout flows.
- R2. Region endpoints (`crates/auth/src/region.rs`): `Region::parse` accepts
  `mainland-cn`/`cn`/`com` and `global`/`ai`; profiles pin
  `mainland-cn` (`https://auth.omnicode.com`, `https://api.omnicode.com/coding/v1`)
  and `global` (`https://auth.omnicode.ai`, `https://api.omnicode.ai/coding/v1`).
  Resolution: explicit region → recognized `OMNICODE_OAUTH_HOST`/
  `OMNICODE_AUTH_HOST` → persisted host → `<home>/region` marker →
  `mainland-cn`; `OMNICODE_OAUTH_HOST`/`OMNICODE_AUTH_HOST` and
  `OMNICODE_BASE_URL` override the explicit/profile endpoint (`oauth_host_for`,
  `base_url_for`).
- R3. Token storage (`crates/auth/src/storage.rs`): `TokenStorage` stores
  `<home>/credentials/<name>.json` (snake_case `TokenInfo`) written atomically
  (create-new temp → write → fsync → chmod 0600 → rename, temp removed on
  failure), credentials dir 0700, `list()` sorted `.json` stems, missing or
  corrupt JSON reads as `None`, other IO errors typed `Storage`; names reject
  empty, leading `.`, `/`, `\` and NUL (`InvalidTokenName`). `remove` is
  idempotent.
- R4. Token lifecycle (`crates/auth/src/token.rs`): refresh threshold is
  `max(300s, 50% of expires_in)` (`expires_at == 0` never refreshes);
  `needs_refresh` compares expiry; `refresh_access_token` posts
  `grant_type=refresh_token`, validates the returned bundle, maps 401/403/
  `invalid_grant` to `Unauthorized`, retries transport/429/5xx up to
  `max_attempts` with exponential backoff, and maps other failures to `OAuth`;
  `revoke_token` posts `/api/oauth/revoke` (`client_id`, `token`, optional
  `token_type_hint`) accepting 2xx; `ensure_fresh_token` loads (missing →
  `MissingToken`), refreshes when forced/needed and re-saves atomically.
- R5. Managed account (`crates/auth/src/managed.rs`,
  `provision.rs`): `ManagedAccount::new` resolves env/marker region;
  `with_region` applies explicit region with env endpoint overrides;
  `with_endpoints` pins hosts for tests/tooling. Egress policy is local for
  loopback/http endpoints and strict otherwise. `login_device` stores the
  token, clears any stored API key and provisions
  `[providers."managed:omnicode"]` (`base_url`, `auth = "bearer"`,
  `wire = "openai-chat"`, `allow_private_network` for local URLs) and sets
  `[model].provider = "managed:omnicode"` when unset/default/anthropic;
  `login_api_key` trims and requires a non-empty key, stores it in
  `credentials.json` under `managed:omnicode`, clears any OAuth token and
  provisions the same provider entry; `logout` removes the token, the API key,
  the provider entry and resets `[model]` provider to `anthropic` (clearing
  the model) when it pointed at the managed account, returning whether anything
  was present; `status` reports region/hosts/credential presence without
  secrets.
- R6. Managed bearer + API (`managed.rs`): `bearer` prefers a stored platform
  API key, else loads the OAuth token (refreshing when within threshold).
  `fetch_userinfo` (`GET {base_url}/me`) decodes `user_id`/`nickname`/`status`/
  `region`/`user_level`/`user_level_name`/`domain`/`domain_name` plus optional
  contact/profile fields and requires a non-empty `user_id`; `fetch_usage`
  (`GET {base_url}/usages`) decodes `usages.{limit_5h,limit_7d,
  limit_month_total,limit_month_code}.used_ratio`/`reset_time` (numeric or
  string ratio) and passes `boosterWallet` through. Both send
  `Authorization: Bearer <credential>`, treat 401/402/403 as
  `ManagedUnauthorized`, and map other non-200s to `Managed`.
- R7. SDK managed-provider wire (`crates/sdk/src/runtime_config.rs`): for
  `managed:omnicode` (or alias `omnicode`) resolution falls back from
  env/credential-store keys to `ManagedAccount::new(home).bearer()`; a missing
  credential returns the `omnicode login` / `/login` hint; a stored OAuth
  token also marks the home configured. Provider requests then carry
  `Authorization: Bearer <token>`.
- R8. CLI (`apps/cli/src/auth_cmd.rs`, `main.rs`): `omnicode login [--region
  mainland-cn|global] [--api-key KEY]`; invalid `--region` errors; device flow
  prints the verification URL/code/expiry to stderr, listens for Ctrl-C to
  cancel (failure exit 1) and prints `Logged in to managed:omnicode.`;
  `--api-key` prints `Logged in to managed:omnicode (API key).`; `omnicode
  logout` clears credentials/config and prints status. TUI (`crates/tui/src/
  auth_cmds.rs`, `commands.rs`, `slash.rs`): `/login [mainland-cn|global]`
  (also `--region <r>`) runs the same flow synchronously and reports login or
  error in the transcript; `/logout` (alias `/disconnect`) clears the
  credential and reports whether anything was logged out.
- R9. Egress (`crates/egress/src/client.rs`): `post_form(url, headers, pairs)`
  sends `application/x-www-form-urlencoded` with percent-encoded keys/values;
  JSON bodies keep `application/json` unless a content type header is already
  present.
- R10. Tests: `crates/auth/tests/storage.rs` (3: round-trip/0600/0700/atomic
  replace, corrupt/missing, unsafe names); `crates/auth/tests/device.rs`
  (4: happy path form fields + callback + stored token, poll result matrix +
  `next_interval`, denied/expired/cancel/timeout without network, refresh /
  retry / unauthorized / revoke / freshness); `crates/auth/tests/managed.rs`
  (4: API-key login provision + logout, device login provision + logout,
  bearer API-key preference + expired OAuth refresh, userinfo/usage decode +
  401 mapping); `apps/cli/tests/auth_login.rs` (3: device login writes token
  and provider config, API-key login + logout clear everything, invalid region
  rejected); `crates/tui/tests/auth_cmds.rs` (1: `/login` then `/logout`
  transcript and credential state); `crates/sdk/tests/managed_auth.rs` (2:
  managed provider sends OAuth token then API key, missing credentials hint).
  Existing workspace tests remain green.

### 0029b — Providers: Vertex, env models, headers, overrides, conformance, reasoning replay

Implemented as W2-13 (2026-12-30).

- R11. Vertex AI wire (`crates/providers/src/vertex.rs`, `types.rs`,
  `presets.rs`, `catalog.rs`, `models.rs`): `Wire::VertexAi` (`vertex-ai`),
  preset `vertex` (aliases `vertexai`/`google-vertex`) using `VERTEXAI_API_KEY`
  and `x-goog-api-key`, wire inference for `aiplatform` hosts/vertex ids and
  catalog parsing. Project/location resolve from `GOOGLE_CLOUD_PROJECT` /
  `GOOGLE_CLOUD_LOCATION` (fallbacks `VERTEX_PROJECT` / `VERTEX_LOCATION`,
  location inferred from `{location}-aiplatform.googleapis.com`, default
  `us-central1`); missing project is a typed config error. Streaming URL is
  `/v1/projects/{project}/locations/{location}/publishers/google/models/{model}:streamGenerateContent?alt=sse`
  (full endpoint base URLs containing `:streamGenerateContent` pass through);
  request body/SSE parsing share the Google GenAI path including
  `thoughtSignature`; `/models` lists `publishers/google/models` ids.
- R12. Model metadata (`crates/providers/src/model_info.rs`,
  `crates/sdk/src/model_metadata.rs`): `ModelOverrides`,
  `ModelCatalogEntry`, `ModelInfo { id, display_name, context_window,
  max_output, capabilities, thinking, reasoning_key, adaptive_thinking,
  thinking_effort }`; `resolve_model_info` merge order override > catalog >
  preset/heuristic (media family metadata + thinking model markers). SDK
  `resolve_for` reads `[models.<alias>]` (exact `provider/model` wins over bare
  model id) plus the in-memory env overlay, local context-length/models.dev
  caches (and legacy `[model].context_window` as fallback), passing resolved
  metadata on `ResolvedRuntime.model_info` and provider instances. Context
  window drives compaction (`compaction_runtime::window_tokens`), max output
  flows to `AgentConfig.max_tokens`/request `max_tokens` (main and child
  model calls), `thinking_effort` overrides runtime effort/request,
  media capabilities drive `ReadMediaFile` gating and `model_image_in`/
  `model_video_in` facts.
- R13. `[models.<alias>]` config (`crates/config/src/models.rs`,
  `src/lib.rs`, `src/merge.rs`): fields `max_context_size`,
  `max_output_size`, `thinking_effort`, `capabilities`, `reasoning_key`,
  `adaptive_thinking`, `display_name`; unknown fields rejected; global/project
  layers merge field-wise per alias; managed replaces the whole map.
- R14. `OMNICODE_MODEL_*` env provider (`crates/config/src/env_model.rs`,
  `crates/sdk/src/runtime_turn.rs`, `harness.rs`): `OMNICODE_MODEL_NAME` is the
  enable switch; `OMNICODE_MODEL_API_KEY` is required when set (startup error,
  validated in `Harness::with_options`). Optional `OMNICODE_MODEL_PROVIDER_TYPE`
  (`omnicode` default, `anthropic`, `openai`, `openai-responses`, `google`,
  `vertex` + aliases), `_BASE_URL` (per-type default), `_MAX_CONTEXT_SIZE`
  (positive int, default 262144), `_MAX_OUTPUT_SIZE`, `_CAPABILITIES`
  (comma list, default `image_in,thinking`), `_DISPLAY_NAME`, `_REASONING_KEY`,
  `_ADAPTIVE_THINKING` (bool), `_THINKING_EFFORT`. `apply_env_model` clones the
  config in memory, inserts provider `__omnicode_env__`, model overrides keyed
  `__omnicode_env__/<model>` and `__omnicode_env_model__`, and points
  `[model]` at it; `config.toml` is never written. An explicit `-m`/session
  model override bypasses the env overlay; env model alone marks a home
  runtime-configured and is honored by prompt, compaction and `/btw` paths.
- R15. Custom headers (`crates/providers/src/custom_headers.rs`,
  `ProviderConfig::request_headers`, `[providers.<id>] custom_headers`):
  `OMNICODE_CUSTOM_HEADERS` is newline-separated `Name: Value`; lines without
  a colon/empty names/invalid header names or values are skipped; last
  duplicate wins case-insensitively. Headers apply only to provider adapter
  requests (chat + `/models`), not MCP/other egress. Precedence is env <
  per-provider config headers < default `accept` (when not set) < auth
  (`Authorization`/`x-api-key`/custom auth header always wins).
- R16. Endpoint admission (`crates/sdk/src/runtime_config.rs`): every resolved
  provider base URL is validated with `parse_base_url` — empty/invalid/
  non-http(s)/credentials-in-URL rejected; public plain `http` rejected unless
  `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP=1` (exact value); loopback/private/
  `.local` hosts allowed. Local base URLs select the local egress policy.
  `GOOGLE_VERTEX_BASE_URL`/`GOOGLE_GEMINI_BASE_URL` supply preset endpoint
  overrides.
- R17. Reasoning replay across wires (`types.rs`, `adapter.rs`,
  `anthropic.rs`, `anthropic_body.rs`, `openai.rs`, `openai_responses.rs`,
  `reasoning.rs`, agent `assistant_blocks`/`turn_emit`, SDK/subagent history):
  `Block::Thinking` gains optional `signature`; `StreamEvent` adds
  `ThinkingSignature` and `CompactionItem`; `ModelResponse` carries
  `thinking_signature` and `compaction_items`; `assistant_message` events
  persist both and history reconstruction restores them. Anthropic signed
  thinking blocks replay with `signature`, unsigned thinking is dropped for
  Claude ids but preserved for non-Claude Anthropic-compatible models, and
  concrete effort maps to `thinking.budget_tokens` (max_tokens bumped above the
  budget) while model `adaptive_thinking` emits `thinking.type = adaptive`.
  OpenAI Chat serializes thinking under the explicit `reasoning_key`, the
  dialect observed from the peer (shared across provider attempts), or
  default `reasoning_content`; inbound scans `reasoning_content`,
  `reasoning_details`, `reasoning` (string or OpenRouter array details); prior
  thinking auto-enables `reasoning_effort: medium` unless effort is `off`.
  Responses emits/replays `reasoning` items (`summary_text` +
  `encrypted_content`) and opaque `compaction` items, capturing both from
  response events. Google/Vertex replay `thoughtSignature` on thought parts.
- R18. Per-wire conformance fixtures (`crates/providers/tests/fixtures/`,
  `tests/conformance.rs`, `tests/vertex.rs`): exact request-body JSON fixtures
  and SSE response fixtures for OpenAI Chat, OpenAI Responses, Anthropic,
  Google GenAI and Vertex; each test fails on any body divergence and asserts
  parsed text/thinking/signature/usage/stop. Vertex fixture also covers URL
  construction, env coordinates, auth header, body shape and `/models`
  listing.
- R19. Tests: config `tests/models.rs` (3: parse/reject unknown, layer merge +
  managed replace, env model parse/validation); providers unit tests
  (model info precedence/heuristics, custom header parsing, reasoning
  extraction, vertex helpers) and integration tests `conformance.rs` (4),
  `vertex.rs` (1), `custom_headers.rs` (1), `reasoning_replay.rs` (4);
  SDK tests `env_model.rs` (1: env runtime, `-m` precedence, no config write,
  startup error), `model_overrides.rs` (1: override > cache/legacy metadata +
  request max_tokens/effort + media capability gating + bare alias),
  `endpoint_admission.rs` (1), `reasoning_persistence.rs` (2: Anthropic
  signature round-trip, Responses reasoning/compaction round-trip). Existing
  workspace tests remain green.
