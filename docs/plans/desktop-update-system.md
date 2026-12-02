# Desktop Update System Plan

Dated 2026-11-28. Scope: package the OmniCode desktop app and wire the full
update path modeled on Kimi Code's desktop updater. This activates owner
decision D3 (packaging/distribution) for the desktop app only.

## Decisions

- **Feed:** GitHub Releases by default (`Hilbras/OmniCode`). A packaged app can
  override the feed at launch with `OMNICODE_DESKTOP_UPDATE_URL` (generic
  provider) so a CDN mirror can be used without rebuilding.
- **Channels:** derived from the app version. Plain `x.y.z` = stable (`latest`
  metadata, 4 h checks). `x.y.z-canary.*` = canary (`canary` metadata, 30 min
  checks, prereleases allowed). `-preview.` builds never update.
- **Auto-download:** off by default, persisted in the desktop state; the
  renderer's existing Settings/update-prompt switch controls it.
- **Rollout:** supported for feeds that carry `publishedAt` + `rollout` in the
  channel YAML. Missing/malformed metadata fails open.
- **Packaging:** electron-builder targets AppImage/deb/rpm, dmg/zip, and NSIS;
  installers are unsigned in this plan (signing/notarization is a follow-up).

## Points to land

1. **Packaging foundation** — add `electron-updater` (runtime) and
   `electron-builder` (dev); move bundled workspace packages to devDependencies
   so only `electron-updater` ships in `node_modules`; add
   `electron-builder.config.cjs`, `dist`/`dist:publish` scripts, icon and
   `desktop-dist` extra resources.
2. **Release metadata** — `app-update.yml` from the GitHub publish config;
   channel chosen from the package version; artifact names
   `OmniCode-<version>-<os>-<arch>.<ext>`.
3. **Channel logic** — pure `releaseChannel.ts`: stable/canary/preview
   detection, channel file name, prerelease/downgrade policy.
4. **Feed resolution** — `app-update.yml` by default; `setFeedURL` generic when
   `OMNICODE_DESKTOP_UPDATE_URL` is set; reject non-HTTP(S) overrides.
5. **Updater controller** — state machine `idle/available/downloading/downloaded/
   error`, serialized checks, 60 s chain timeout, 30 s manual timeout, 10 s
   initial delay, 4 h/30 min intervals, `autoInstallOnAppQuit`, no downgrade.
6. **Auto-download** — controller reads the persisted setting; changing it from
   Settings applies live; downloaded updates never auto-install without quit or
   explicit restart.
7. **Rollout** — SHA-256 bucket of `deviceId:version`, batch delays, uncovered
   buckets delayed 24 h, fail-open parsing, manual checks bypass.
8. **Device identity** — persisted random device id in desktop state (no PII,
   never logged).
9. **Release notes** — carry `UpdateInfo.releaseNotes` into the status (string or
   electron-updater note list); show English notes in the existing Markdown
   dialog. Optional CDN changelog fetch stays behind a base-URL env override.
10. **IPC + events** — replace the stubbed status/check/download/install/
    auto-download handlers; push every status change on `updateStatus`.
11. **Install/quit** — `quitAndInstall(true, true)` only from `downloaded`;
    stop timers on quit; downloaded updates apply on normal quit via
    `autoInstallOnAppQuit`.
12. **Failure handling** — background check errors are logged (no tokens/URLs
    with credentials), download errors surface as `error`, manual checks resolve
    `unsupported` in dev/unpackaged, `update-not-available` resets to idle.
13. **Tests** — rollout bucket/delay/fail-open; channel derivation; controller
    transitions, serialization, auto-download behavior, install guard; feed
    override acceptance.
14. **Docs + gates** — update `AGENTS.md`, desktop README, and this execution
    log; run desktop/web typechecks, desktop tests, targeted oxlint, repo
    guards; build renderer/main; run `electron-builder --dir` and at least one
    Linux artifact build.

## Acceptance criteria

- Dev (`electron .`) reports `unsupported` and never talks to a feed.
- A packaged build has `app-update.yml`, `desktop-dist`, the icon, and
  `node_modules/electron-updater`; it starts from `dist-app/linux-unpacked`.
- A packaged build with `OMNICODE_DESKTOP_UPDATE_URL` pointing at a local feed
  calls `<feed>/<channel>-linux.yml` (or `latest-linux.yml`) and maps
  `update-available` to the renderer pill.
- Stable installs reject canary versions and vice versa; preview builds never
  check.
- Manual check bypasses rollout; automatic check honors it; absent metadata
  never blocks updates.
- All desktop tests/typechecks, targeted oxlint, and `pnpm check:guards` pass.

## Risks / limits

- GitHub Releases feed requires public releases (or a token) and
  electron-builder publish credentials. The rolling `desktop-latest` deb feed
  is now published; macOS/Windows feeds still need their first publish.
- mac auto-update needs a signed/notarized app; unsigned local builds are for
  layout verification only.
- Forced-upgrade policy (`client_upgrade_policy.desktopMinVersion`) is already in
  the renderer; this plan does not add server policy production.
- Region-specific feeds (Kimi's `.com`/`.ai` split) are replaced by the
  env-override generic feed.

## Execution log

**2026-11-28 — all points landed.**

1. Packaging foundation: `electron-updater ^6.8.11` is the only production
   dependency; workspace deps moved to devDependencies because the main bundle
   inlines them. `electron-builder 26.18.0` + `electron-builder.config.cjs`
   target AppImage/deb (rpm when `rpmbuild` exists), dmg/zip, NSIS; `desktop-dist`
   and `build/icon.png` are extra resources; `pack:dir`/`dist`/`dist:publish`
   scripts and `pnpm dist:desktop` added.
2. Release metadata: `app-update.yml` generated with GitHub owner/repo and
   channel `latest`; artifact names `OmniCode-<version>-<os>-<arch>.<ext>`;
   `desktopName`/`syncDesktopName` set so the packaged entry is
   `com.hilbras.omnicode.desktop`.
3. Channel logic: `src/main/update/releaseChannel.ts` + tests.
4. Feed resolution: `src/main/update/updateFeed.ts`; GitHub by default,
   `OMNICODE_DESKTOP_UPDATE_URL` generic override, http(s) only, credentials
   rejected; tests.
5. Controller: `src/main/update/updateController.ts` with state machine,
   serialized checks, 60 s chain timeout, 30 s manual timeout, 10 s initial
   delay, 4 h/30 min cadence, no downgrade (re-applied after the channel setter
   flips it), no install outside `downloaded`.
6. Auto-download: desktop state default is now off, read by the controller and
   updated live through IPC; tests cover automatic vs on-demand download.
7. Rollout: `src/main/update/updateRollout.ts` with Kimi-parity buckets/delays,
   24 h uncovered delay, fail-open parsing, manual bypass; tests pin the same
   bucket vectors.
8. Device identity: persisted `deviceId` in `desktop-state.json` (UUID, never
   logged).
9. Release notes: `UpdateInfo.releaseNotes` mapped into the status; optional
   `<base>/binaries/<version>/changelog.{en,zh}.md` fetch.
10. IPC: status/check/download/install/auto-download handlers wired to the
    controller and sender-validated; status pushes on `updateStatus`.
11. Install: `quitAndInstall(true, true)` after the download state; updater
    timers stop on quit; `autoInstallOnAppQuit` left enabled.
12. Failure handling: background errors log, download errors surface, manual
    checks resolve `unsupported` when the controller is absent, no feed contact
    in dev.
13. Tests: 40 desktop tests (8 files), including 12 controller cases.
14. Validation: desktop `tsc` clean; targeted oxlint 0 findings; desktop tests
    40/40; full workspace `pnpm check:guards` green; `electron-builder --dir`
    produced a starting packaged app (updater log `auto-updater started on
    channel latest`); final AppImage (136 MB), deb (110 MB), and
    `latest-linux.yml` built under `dist-app`. Packaged update smoke against a
    local generic feed: `GET /latest-linux.yml` → status `available 0.2.0` with
    release notes, a subscribed renderer received the pushed status, manual
    check `{outcome:'available'}`, `downloadUpdate` → `downloaded`. The same
    unpackaged build reports `{state:'idle'}` / `{outcome:'unsupported'}` and
    makes no feed request. Dev `initAutoUpdater` also skips when the version is
    `-preview.` and when no channel can be derived.

**2026-11-28 — fixed-tag feed correction.**

A packaged live check exposed the first real failure: the GitHub provider
resolved the repository's newest release, which is the CLI tag
`@hilbras/omnicode@1.7.4`, so it requested
`.../releases/download/@hilbras/omnicode@1.7.4/latest-linux.yml` and got 404.
Desktop releases now use two rolling generic-feed tags instead:
`desktop-latest` and `desktop-canary-latest`
(`src/main/update/updateFeed.ts`). `scripts/publish-desktop-update.mjs`
(`pnpm --filter @hilbras/omnicode-desktop publish:update`) creates/updates the
tag for the package version's channel and uploads `dist-app/` with
`gh release upload --clobber`.

A missing channel manifest is now a distinct outcome, not a check failure: a
404 whose URL names `latest*.yml`/`canary*.yml` resolves manual checks as
`latest` and logs a background warning, while every other 404 stays an error.
This is what makes the checker usable before the first feed publish; once
`publish:update` runs, the same path serves real updates. The controller also
treats `checkForUpdates()` resolving `null` (electron-updater's "this install
cannot update", e.g. a `--dir`/deb launch without `APPIMAGE`) as `unsupported`
immediately instead of waiting for an event that never comes. Desktop tests are
now 43 (8 files, 15 controller cases), all passing.

**2026-11-29 — Linux is deb-only and the feed is live.**

Owner decision: Linux update delivery depends on the `.deb`, not the AppImage.
The Linux target list is now `['deb']`; `latest-linux.yml` lists only
`OmniCode-<version>-linux-amd64.deb`, and `electron-updater` selects
`DebUpdater` from `resources/package-type=deb` (including a `linux-unpacked`
launch, which is how the checker was being tested). The first rolling feed was
published to `desktop-latest` (deb + `latest-linux.yml`); a real packaged check
now fetches the public YAML and reports `latest` at the current 1.6.1 version.
The 1.6.0 bump (from 0.1.0) was deliberate: it supersedes the installed 1.5.34
build, so that client's own feed check can migrate it to the new shell.

Owner decision on the managed account provider: hide its UI for now
(`MANAGED_AUTH_ENABLED = false` in the renderer). `auth.omnicode.com` and
`api.omnicode.com`/`.ai` have no DNS; the shared OAuth client id already
matches Kimi's public CLI client, but no OmniCode backend exists. Custom
providers remain available, and the login code stays in place for later. This
also hides the Account and Remote Control settings tabs, the onboarding login
step, the provider-panel managed row, and the user-menu sign-in entry.

**2026-11-29 — Wayland startup window fix (1.6.1).**

The installed 1.6.0 app started with its window minimized: `createWindow()`
called `win.maximize()` while the window was still hidden (`show: false`), and
on Wayland that leaves the surface minimized even after `show()`. The window
object existed, the renderer booted, and the process stayed alive — the user
saw nothing. Fix: show first, then maximize; `restore()` before `show()` in
both `ready-to-show` and `loadRenderer()`. Verified through the main-process
inspector: before the fix `{visible:false,minimized:true}`, after
`{visible:true,minimized:false,maximized:true}` in both the dev and packaged
1.6.1 builds. 1.6.1 is published to `desktop-latest`.

**2026-11-29 — startup stall from the user-global skill root (1.6.2).**

The desktop app could take ~25s to show a window after launch (and block
skill-catalog requests during edits) because the engine's
`mergeAllAvailableSkills` default merged the OS user root
`~/.agents/skills`. On this machine that directory is 2,268 symlinked
third-party skill folders; parsing and watching them dominated startup and
matched the ~25s "clicked but nothing happened" window. Kimi's app does not
ingest that CLI/agent root. The desktop server now sets
`OMNICODE_USER_GENERIC_SKILLS=false` before `startServer`; `~/.omnicode/skills`
(60) and project `.agents/skills` (9) still load. Measured on the real home:
window visible in ~20ms, no global-skill warnings. 1.6.2 is published; set the
env to `true` to opt back in.

**2026-11-29 — out-of-process server and chat timeline gutter (1.6.3).**

The app still showed GNOME's “application not responding” under load because
the Fastify/engine server ran in the Electron main process: any heavy session
replay, skill scan, search, or tool work blocked the same event loop that
services the window. 1.6.3 moves the server into an Electron utility process:
`src/server/main.ts` builds `out/server.cjs`, `startDesktopServer` forks it,
waits for a `{type:'ready',origin,token,homeDir}` message (30s timeout), and
sends `{type:'close'}` on quit (5s grace, then kill). The main bundle drops from
~15 MB to ~60 KB. Packaged asar smoke: the renderer boots, the utility child
serves `/health`, and closing the window removes both processes.

The chat timeline rail (`ConversationToc`, absolutely positioned at the pane's
left) overlapped message text once the content widened to 1520px. Chat content
now reserves a 68px left gutter when the timeline has entries
(`.chat-main.with-toc`), leaving the empty first page unchanged.

**2026-11-29 — start-page mascot and file-type icons (1.6.4).**

Two renderer feedback items: the empty composer now shows the OmniCode peek
mascot half-hidden behind the card (`.empty-mascot`, 18px overlap, start page
only), matching the Kimi start-page face; and file tool rows show the file-type
icon from `public/material-icons` next to the filename. `ReadTool`,
`EditTool` (read/write/edit), `GlobTool` and `GrepTool` use a shared
`FileTypeIcon`; the mapping covers special names (package.json, Dockerfile,
tsconfig, README/license) and common extensions with a document fallback. The
web Vite config serves `/material-icons` in dev and copies the directory into
each renderer build via a small plugin, so the desktop `app://renderer` protocol
serves the same paths. 1.6.4 published.

**2026-11-29 — launcher shadowing fix (post-1.6.4).**

A packaged smoke run of `dist-app/linux-unpacked/omnicode` rewrote
`~/.local/share/applications/com.hilbras.omnicode.desktop` to `Exec=` that
unpacked path, shadowing the deb's `/usr/share/applications` entry. This made
"clicking the icon" launch a build-tree binary and reproduced the earlier
"icon seems dead / wrong instance" confusion. `installLinuxDesktopEntry` now
sees a system entry (respecting `XDG_DATA_DIRS`, default `/usr/local/share` and
`/usr/share`) and removes only its own marked per-user entry so the installed
app wins; it still creates an entry when nothing is installed. Covered by
`test/linuxDesktopEntry.test.ts` (3 cases; desktop suite 46).

**2026-11-29 — settings, catalog, model search, and continue (1.6.5).**

Seven renderer/server feedback items landed. Settings widened from
`min(980px,96vw)`/`max-width:min(880px,96vw)` to 1180px. The About version now
comes from `apps/omnicode-desktop/package.json` for desktop builds (the web
config previously hardcoded `0.1.0`, which the bunde proved: 1.6.5 present,
zero `0.1.0` occurrences). Markdown links use `--color-accent` (gold) through a
`:root` override that lands after `markdown-tokens.css`.

Settings gained **Skills** and **Subagents** tabs (`CatalogPanel`) backed by
the v2 catalog endpoints. The vendored app-core predated those routes, so it
gained a minimal `restBasePath` option on `DaemonHttpClient`, a `/api/v2`
lane, `AppCatalogEntry`, and `listCatalogSkills`/`listCatalogAgents` (host
routing: local). The panel passes the visible workspace root so project entries
appear; search filters name/description/when-to-use/source/path.

The composer model dropdown (custom menu on Linux; the native menu has no
search field) gained a search input filtering starred, current-provider, and
all-provider groups by display name, wire model, provider, id, or provider
label, with a no-match row. The matcher is `composer/modelSearch.ts` with
three tests.

`:continue` is now a session action (`continueSessionAction`): it resolves the
main agent and submits a `Continue.` user entry with a `system_trigger` origin
so the synthetic prompt does not render as a user bubble. A server route test
asserts `{continued:true}` instead of the former
`session_id: unsupported action: …:continue` 40001.

On the Read question: the session wire showed 306 tools including `Read` at
the time and only `Bash` tool calls; the empty-tools request was the
memory-extraction side call. No engine change was made — the agent chose Bash
despite the Bash tool description telling it to use `Read` for `cat`/`head`.

**2026-11-29 — MCP settings page and on-demand tool loading (1.6.6).**

Owner feedback: a 256-tool REA MCP server was present in every request, the
model defaulted to Bash, and Settings had no MCP page. The engine already had a
per-server `deferred` flag but it only reached dynamic disclosure when the model
declared `dynamically_loaded_tools`; the free DeepSeek models do not. Tool
disclosure is now decided by `toolDisclosurePolicy`: any registry tool with
`disclosure: deferred` enables disclosure for a tool-capable model, while
explicitly naming deferred MCP tools; the global `tool-select` flag remains the
opt-in for capable models without deferred servers. Settings gained an **MCP**
tab (`McpPanel`) listing servers, transport, source, Enabled and **Load tools on
demand** switches, and Remove for mutable entries. The vendored app-core gained
`AppMcpServerEntry`, `listMcpServers`, `updateMcpServer`, `removeMcpServer` over
the v2 routes. Use it on REA: the top-level tool list drops from 306 to 50 and
the model loads only the REA tool it asks for.

**2026-11-29 — first-turn model binding fix (1.6.7).**

A new session could fail its first turn with
`[model.not_configured] Model not set` even though a default model and a valid
provider were configured. The client sends `agent_config.model` with
`POST /sessions`, but the create handler created the session without applying
it; the client then patched its local session model, so the pre-submit
`settleSessionSettings` check found the model already "set" and skipped the
profile write. The first prompt therefore reached an unbound main agent, failed,
and a later profile update bound the model and continued the turn. The create
handler now applies `agent_config` through `applySessionAgentConfig` before
replying and resolves live session facts for the response. The prompt route also
binds an unbound agent to the default profile/model before submitting (missing
default model is still ignored so the existing runtime `model.not_configured`
behavior remains). Regression tests cover both paths.

**2026-11-29 — update download throughput (parallel ranges).**

Owner report: "when download the update it download it very slow". Measurements
on the owner's line: one HTTPS connection to the release asset ran at
42–100 KB/s (npm/jsDelivr/Cloudflare baselines 84–161 KB/s), while 4–8 range
requests in parallel aggregated 0.4–1.0 MB/s. The 115 MB deb would need ~19–45
minutes single-stream, and `electron-updater` downloads a deb over one Chromium
request with no resume: a drop restarts from zero.

`apps/omnicode-desktop/src/main/update/parallelDownload.ts` now wraps the
updater's `httpExecutor.download` with a range downloader: a 1-byte probe reads
`Content-Range`, then 8 workers fetch 2 MiB ranges into the destination file at
absolute offsets, retrying a failed range instead of the whole file. It falls
back to the stock single-stream download when the server ignores ranges (probe
status 200 or a mid-download 200), when the file is below 8 MiB, or when
`OMNICODE_DESKTOP_UPDATE_PARALLEL=0`. `electronRangeTransport.ts` implements the
transport with Electron `net.request` (manual `followRedirect`, so the GitHub
302 to `release-assets.githubusercontent.com` keeps the `Range` header) and one
session partition per worker: measured 4 MB through a shared partition took 68 s
(HTTP/2 multiplexing serializes over one socket) versus 14.7 s across separate
partitions. sha512 verification stays with `electron-updater` after the file is
written, so a corrupt range plan fails the update instead of installing.

Tests: `apps/omnicode-desktop/test/parallelDownload.test.ts` (range parsing,
full-file equality over concurrent ranges, 200 fallback, size fallback, range
retry, content-range mismatch, cancellation). An Electron harness against a
local range server verified the transport end to end, digest included. The
improvement reaches the installed app only with the next published release.

**2026-11-29 — 1.6.8 release batch.**

One release carrying the changes accumulated after 1.6.7: the range-parallel
update downloader (`parallelDownload.ts` + `electronRangeTransport.ts`), the
OmniCode light/dark logo with a left/right sway in the "Working…" row, the
Skills/Subagents/MCP settings card grids with click-through detail dialogs and
skill enable/disable, and the sidebar list-loading spinner. Version bumped to
1.6.8; release gates green (desktop 54 tests, web 7, both typechecks, guards,
lint) before `dist` + `publish:update` to `desktop-latest`. The REA `deferred`
change is machine config, not part of the package.

**2026-11-29 — 1.6.9 release batch.**

1.6.9 carries the settings-management batch (skills/subagents create, import,
export, content viewer and user-level delete; MCP add, connection test,
JSON import/export and OAuth sign-in/out; the MCP auth client moved from the
removed v1 endpoints to the v2 `::` contract), the corrected sidebar spinner
(per-row, before the session title; the section-header spinner was removed), and
a wider update status: `UpdateStatus` now carries `transferred`, `total` and
`bytesPerSecond`, and the update dialog shows live speed and ETA while the deb
downloads. The 1.6.8 → 1.6.9 hop is the first one downloaded by the
range-parallel updater, so it doubles as production validation of that path.

**2026-11-30 — 1.6.10 patch.**

Repairs the MCP colon-path bug shipped in 1.6.9: the client sent
`/mcp/servers::test` and `/mcp/auth::*`, but Fastify registers `::` as an
escaped literal colon, so the Test and OAuth buttons 404'd. Client paths are now
single-colon. Adds `POST /api/v2/mcp/servers:tools` + an explicit **Show tools**
button in the MCP dialog (connect once, list names/descriptions), and extracts
`formatBytes`/`formatDuration` with tests for the update speed/ETA display.
Version 1.6.10; desktop 54 and web 10 tests green before packaging.
