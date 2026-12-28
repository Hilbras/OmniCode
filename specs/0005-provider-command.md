# `/provider` command + slash popup design (old TUI parity)

Status: implemented 2026-12-22 (`crates/tui/src/pages/providers*.rs`, `provider_runtime.rs`,
`provider_apply.rs`, `pages/widgets*.rs`, `commands.rs`, `chrome.rs`). Verified against old TUI PTY
frames (`ev_b3f326eb…` old manager/add picker, `ev_e6f4efad…` old slash popup) and new TUI PTY
(`ev_926c1169…`, `ev_ec609ce9…`).

## `/provider` manager

- PR1. Header: full-width rule, ` Providers`, hint `↑↓ navigate · Enter select · E edit key · D delete · Esc cancel`.
- PR2. Rows: one per configured provider, labelled with the builtin label or the provider id; custom-registry
  imports from the same URL group into one row labelled `host[:port]/path` with all their provider ids;
  the active model's provider row shows `← current`; each row shows the base URL underneath; a synthetic
  `[ Add New Platform ]` row is always last (Enter on it or on an empty list opens Add).
- PR3. `↑↓` move, `←→`/`PgUp`/`PgDn` page (8 rows/page, ` Page N/M`), `Enter` on a provider opens the
  model picker scoped to that platform's providers (Tab still reaches other providers), `E` replaces the
  API key behind the row, `D` arms an inline `Delete platform "<label>"? [y/N]` confirmation, `Esc` closes.
- PR4. Delete removes all providers in the row, their stored credentials and clears the active model if
  it belonged to that provider.

## Add provider flow (`[ Add New Platform ]`)

- PR5. Source picker (` Add provider`, hint `↑↓ navigate · ←→ page · Enter select · Esc cancel`): built-in
  vendors in old order (Cline, OpenRouter, OpenCode Zen, OpenCode Go, NVIDIA, NaraRouter, Token Harbor,
  OpenAI, Anthropic, Google Gemini, xAI Grok, Groq, Qwen, MiniMax, DeepSeek, Mistral, Hugging Face) then
  `Custom endpoint`, `Known third-party provider`, `Custom registry (api.json)`; paged 8/page.
- PR6. Built-in vendor: masked API-key dialog titled `Enter API key for <Name>` with console URL, key-prefix
  hint and replace/local-save subtitles; save key to `credentials.json` (mode 0600), write provider with
  wire/auth/header/models, discover `/models` (old order — provider record exists before discovery, a
  rejected key stays saved), then open the scoped model picker.
- PR7. Custom endpoint: `Add a custom provider` dialog with `Base URL`, `API key (optional)` (masked),
  `Authentication` cycle (`Bearer token` / `API key` / `None`); live URL validation (http(s), local-host-only
  plain http, no credentials); id derived from the URL with collision suffixes; local endpoints get
  `allow_private_network`; empty key forces `none` auth; then discover models and open the scoped picker.
- PR8. Known third-party provider: fetch models.dev (`https://models.dev/api.json`) through egress, searchable
  `Select a provider` picker, masked key prompt, provider + models persisted, then scoped model picker.
  Section errors are surfaced as notices, never panics.
- PR9. Custom registry (`api.json`): dialog `Import custom provider registry` (`Registry URL`,
  `Bearer token (optional)` masked); parses `{id,name,api,type,env,models}` entries, skips unsupported
  wire types, persists each provider with `source_url` so the manager groups them; token stored per provider.
- PR10. Any failure reverts to the manager with a status line; Esc cancels back to the manager.

## `/model` picker hooks used by `/provider`

- PR11. Scoped opening: `ModelPage::scoped(state, provider_ids)` activates the matching provider tab;
  selecting a model persists `provider = "<id>"` + `model = "<id>/<model>"` in `config.toml`.
- PR12. `Ctrl+R` refreshes `/models` for every configured provider and rebuilds tabs/rows (status notice
  reports new models or failures); provider label lookup uses the shared preset table.

## Slash popup design (old `WrappingSelectList`)

- SP1. Opens immediately on `/`, stays live while typing the command name.
- SP2. Rows: `→ ` pointer on the selected item, **no** leading `/` in labels, 2-space gutter; primary
  column width = widest label + 2 clamped to 12..=32; description column starts after the gap; descriptions
  wrap to at most 2 lines (ellipsis on overflow) with the continuation line aligned to the description column;
  selected row's primary text (and first description line) uses primary color, others `text` + `text_muted`.
- SP3. Alias matches: label shows `name (alias, ...)`; primary-name matches outrank alias matches on score
  ties; fuzzy token matching mirrors the old scorer (consecutive/word-boundary bonuses, exact match first).
- SP4. Descriptions prepend the command's argument hint: `argumentHint — description`.
- SP5. `(selected/total)` counter shown whenever the list is scrolled; `↑↓` move, `Tab` accepts (`/name `),
  `Enter` accepts + submits (old `tui.select.confirm`), `Esc` dismisses; popup rows are drawn inside the
  editor box, max 8 visible rows with centered scrolling.
