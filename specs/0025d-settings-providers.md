# Daemon — config, models, providers, skills, tools and MCP routes (0025d)

Continuation of `specs/0025-daemon.md` (W3-04).

## Requirements

### 0025d — Config, models, providers, skills, tools, MCP routes

- R34. Layered config (`crates/config/src/layered.rs`): `load`/`load_with`/`read_layered` merge
  the user's `<home>/config.toml` with a managed document named by `OMNICODE_MANAGED_CONFIG`
  (default `/etc/omnicode/config.toml` when present); a section the managed document mentions
  replaces the user's wholesale, managed policy statements append after the user's, and
  `managed_sections()`/`is_managed(section)` report what is locked. The SDK's effective reads
  (`SessionHandle::prompt`, `Harness::{create_session_in,delete_session,…}`, `attach_servers`)
  and the CLI's `[daemon]` section load through `read_layered`; `write_toml_atomic` writes a
  TOML document via temp file + rename with mode 0600
  (`managed_document_replaces_sections_wholesale_and_is_reported`,
  `without_a_managed_document_the_user_file_is_the_effective_config`,
  `managed_policy_statements_rank_above_the_user_layer`,
  `managed_path_prefers_the_variable_and_ignores_missing_files`,
  `atomic_writes_are_private_and_replace_the_previous_document`).
- R35. Config routes: `GET /api/v1/config` (read) returns the effective sections as JSON with
  secrets redacted (`api_key`, `token`, `secret`, `password`, `authorization`, `access_token`,
  `refresh_token`, and every value of `custom_headers`/`headers`/`env`), the locked `managed`
  section names, `user_path` and `managed_path`; `PUT /api/v1/config` (admin) body
  `{set?: {section: {…}}, unset?: ["dotted.path"]}` merges `set` into the user document
  (objects recursively, anything else replaces), removes `unset` paths, refuses unknown sections
  (`400 invalid_request`), refuses managed sections (`403 managed_policy`, new pinned code), and
  validates the whole result as a `Config` before writing the user document only
  (`redaction_hides_secret_values_but_not_key_names`,
  `patches_merge_tables_refuse_managed_and_unknown_sections`,
  `unset_removes_dotted_paths_and_invalid_values_are_refused`,
  `config_get_redacts_and_put_patches_the_user_document`,
  `managed_sections_are_effective_reported_and_locked`).
- R36. Providers (`routes/providers.rs`, `service/{providers,providers_edit}.rs`):
  `GET /api/v1/providers` (read) lists vendor presets and configured entries with derived
  `base_url`/`wire`/`auth`/`header`/`api_key_env`/`models`, `preset`, `configured`, `has_key`,
  `denied` (policy `provider.use`) and `managed`; `POST /api/v1/providers` (admin) validates
  id/base URL/wire/auth, derives the id from the URL when absent, stores `api_key` only in the
  credential store, `409 conflict` on duplicates; `PATCH /api/v1/providers/{id}` (admin) is a
  partial update (presets materialize defaults; an empty `api_key` removes the credential);
  `DELETE /api/v1/providers/{id}` (admin) removes the entry and credential;
  `POST /api/v1/providers/{id}/check` (read) resolves through `resolve_runtime` and returns
  `{ok, model, effort, has_key, error?}` without ever returning a key
  (`wire_and_auth_names_round_trip_through_validation`,
  `add_update_and_remove_a_custom_provider_without_leaking_the_key`,
  `bad_bodies_are_rejected_before_anything_is_written`,
  `providers_crud_catalog_check_and_grants`).
- R37. Models: `GET /api/v1/models` (read) returns the offline catalog (`default` alias plus
  preset and configured models as `provider/model` aliases); `GET /api/v1/providers/{id}/models`
  (read) lists known models; `POST /api/v1/providers/{id}/models` (admin) runs live `/models`
  discovery (25 s timeout, preset-filtered, not saved); `POST /api/v1/models/refresh` (admin)
  discovers and persists per configured provider and reports `{refreshed, failed}` (under a
  managed `providers` section it discovers without saving)
  (`catalog_lists_presets_then_entries_and_the_default_alias`, `providers_crud_catalog_check_and_grants`).
- R38. Skills (`routes/skills.rs`): `GET /api/v1/skills?cwd=` (read) returns the
  policy-filtered catalog from `Harness::skills_catalog` (`{skills, cwd}`; default cwd is the
  daemon home, a non-directory cwd is `400 invalid_request`); `GET /api/v1/skills/{name}?cwd=`
  returns `{skill, body}` (`404` unknown); `POST /api/v1/skills/{name}/activate` (interactive)
  body `{cwd?, args?}` renders the user-slash activation `{activation, text}` without
  persisting anything (`404` unknown, `400` when model invocation is disabled)
  (`skills_catalog_detail_activation_and_grants`).
- R39. Tools: `GET /api/v1/tools` (read) returns the builtin registry with each tool's
  `parameters`, `read_only`, `destructive`, `concurrent_safe` and `source`
  (`tools_catalog_lists_the_builtin_registry`).
- R40. MCP (`/api/v2/mcp`, `routes/mcp.rs`, `service/{mcp,mcp_auth}.rs`): `GET` (read) lists
  configured servers (`transport`, `enabled`, `target`, `auth`, `oauth`, `pending`); `POST`
  (admin) adds `{name, config}` in the `mcpServers` shape (`409 conflict`, invalid name or
  config `400`); `PATCH /{name}` (admin) replaces the entry and/or `enabled`;
  `DELETE /{name}` (admin); `POST /{name}/test` (admin) connects, lists tools and pings within
  20 s and always answers `200 {ok, error?, tools, latency_ms, oauth?}`; `GET /{name}/auth`
  (read) reports `{configured, oauth, pending}`; `POST /{name}/auth` (admin) starts the
  loopback OAuth login (5-minute expiry), returns `{authorization_url, expires_in_ms}` and
  stores the tokens in the background (`409 conflict` while pending, `400` for stdio);
  `DELETE /{name}/auth` (admin) revokes. The document `<home>/mcp.json` is read/written only
  through the shared `omnicode_mcp::config_file::{config_path, load, document, save}` (atomic,
  0600), which the CLI `mcp_cmd.rs` now shares (`server_entries_round_trip_through_the_shared_document`,
  `invalid_entries_and_oauth_on_stdio_are_refused`,
  `missing_file_is_empty_and_saves_round_trip_privately`,
  `malformed_documents_name_the_path_instead_of_resetting`,
  `mcp_servers_crud_test_and_auth_status`).
- R41. Contracts: request/response models live in `settings_models.rs`/`mcp_models.rs`
  (re-exported from `models.rs`), the routes joined `openapi_routes_settings.rs`
  (`SETTINGS_ROUTES`), `specs/daemon/*` is regenerated, and `tests/models.rs` deserializes the
  live responses of every new model (`settings_models_match_live_responses`).
