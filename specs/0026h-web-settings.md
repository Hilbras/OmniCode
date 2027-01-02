# 0026h — Web settings, providers, account, onboarding, MCP/catalog admin

Status: **implemented 2027-01-02** (WEB-18..WEB-20).

## Requirements

- R1. Settings shell (`features/shell/SettingsPanel.vue`) provides a
  searchable tab list: General, Providers, Account, Agent, Skills, MCP,
  Plugins, Connectors, Shortcuts, Advanced, Experiments, Archived, About.
- R2. General/Appearance shows theme (data-testids `theme-dark`/`theme-light`),
  palette style (studio/oc2), language (`locale-select`), connection info
  (version/grant/home/capabilities), default model and provider count.
- R3. Archived tab lists archived sessions and restores them; About shows
  version/identity copy; Connectors loads `/connections` (providers, MCP,
  account summary).
- R4. Existing persisted theme/locale behavior and e2e tests stay green.
- R5. Agent/Advanced/Experiments tabs render redacted effective config,
  managed-section lock chips, user/managed paths, and experiment toggles
  (memory/file_restore) through `PUT /config`.
- R6. Shortcuts tab lists resolved bindings with scope badges, captures new
  key combos, validates/rejects conflicts, persists overrides and resets
  individual/all bindings.
- R7. Plugins/skills/MCP tabs reuse the upgraded catalog panels.
- R8. Providers tab: add/edit provider (id/base URL/wire/auth/header/
  api_key_env/write-only api_key/models/private-network), remove, check,
  discover models, refresh all, default-model selector.
- R9. API keys are write-only sentinel inputs; blank keeps the stored key,
  non-empty replaces it; keys are never returned in responses or stored in
  localStorage.
- R10. Provider actions surface daemon errors inline/toasts; preset,
  configured, has_key and denied badges render from typed `ProviderView`.
- R11. Account tab: status (region/OAuth host/base URL/token/key presence),
  device-code login with user-code/verification URL and polling, API-key
  login, logout, profile (userinfo) and plan usage views.
- R12. Device login polls until complete/failed and stops on unmount.
- R13. Server auth dialog exchanges token/password through
  `/api/v1/auth/exchange`, switches client to cookie mode and reloads; 401
  responses open the dialog from AppShell.
- R14. Onboarding wizard covers language, theme/palette, provider reminder,
  workspace path and first-session creation; persisted completion marker in
  localStorage; shown when the daemon has no sessions on first boot.
- R15. Tests: e2e theme/locale persistence; typecheck pins generated account/
  provider DTOs; unit tests cover keymap/client.
- R16. MCP admin supports stdio/http/sse add, JSON edit, enable, remove, test
  latency/tool count, OAuth start/open/revoke, pending/oauth badges.
- R17. Skills admin shows descriptions/source/trust, detail body and activation
  through the activation route; plugin list shows version/source/enabled.
- R18. Plugin install accepts a local directory path; diagnostics list and
  engine host version are shown.
- R19. Catalog panels refresh from daemon after every mutation and report
  failures as toasts/alerts without losing the current list.
- R20. All settings panels call the daemon through the client; no direct
  engine/file access; managed/denied states surface daemon policy errors.
