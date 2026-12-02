# OmniCode Desktop

Electron shell around the `apps/omnicode-web` renderer. The renderer is the web
build (desktop defines are injected by `vite.config.ts`), not a fork.

## How it runs

- The OmniCode server runs **out of process** in an Electron utility process
  (`out/server.cjs`), not in the Electron main process. The main process waits
  for its `ready` message with the loopback origin and bearer token, so heavy
  session replay, skill scans, or tool work cannot freeze the window. Web assets
  are served from `desktop-dist`, and the renderer is loaded from the privileged
  `app://renderer` scheme.
- The preload injects `window.kimiDesktop` (the bridge the vendored renderer
  already expects): menus, dialogs, clipboard, themes, fullscreen, sleep
  prevention, updates, provider-model fetch, quit confirmation, deep links.
- Origin and bearer token reach the renderer as URL parameters
  (`kimi_origin`, `#token=`); the token is the persistent one in
  `~/.omnicode/server.token`, shared with the CLI.
- `OMNICODE_HOME` selects a different server home. `OMNICODE_DESKTOP_RENDERER_URL`
  points the shell at a Vite dev server instead of `desktop-dist`.
- On Linux the app writes a per-user launcher at
  `~/.local/share/applications/com.hilbras.omnicode.desktop` only when no
  system entry exists (the deb installs one under `/usr/share/applications`).
  It removes its own stale entry instead of shadowing the installed app, so
  running an unpacked build once cannot repoint the desktop icon at a build
  directory.

## Commands

```bash
pnpm --filter @hilbras/omnicode-desktop dev       # tsdown main + Vite renderer + Electron
pnpm --filter @hilbras/omnicode-desktop build     # renderer -> desktop-dist, main -> out
pnpm --filter @hilbras/omnicode-desktop start     # run the built app
pnpm --filter @hilbras/omnicode-desktop pack:dir  # electron-builder unpacked app
pnpm --filter @hilbras/omnicode-desktop dist      # installers (no publish)
pnpm --filter @hilbras/omnicode-desktop dist:publish
pnpm --filter @hilbras/omnicode-desktop publish:update  # upload dist-app/ to the rolling feed tag
pnpm --filter @hilbras/omnicode-desktop typecheck
pnpm --filter @hilbras/omnicode-desktop test
```

`dist` writes a `.deb` (the Linux update target) plus the channel metadata
(`latest*.yml`) into `dist-app/`, and dmg/zip or NSIS on the other platforms.
Linux updates deliberately use `DebUpdater`, so install the `.deb` once; a
`linux-unpacked` launch still selects it because electron-builder writes
`resources/package-type=deb`.

## Updates

- `electron-updater` runs in the packaged app only; `electron .` and other
  unpackaged runs report `unsupported` and never contact a feed.
- The packaged app reads a fixed-tag generic feed:
  `https://github.com/Hilbras/OmniCode/releases/download/desktop-latest/` for
  stable and `.../desktop-canary-latest/` for canary. This keeps desktop
  updates independent of CLI release tags.
  `publish:update` creates or replaces that tag's channel YAML and deb
  (`gh release upload --clobber`); the stable `desktop-latest` feed is already
  live. Create the tag once with the first publish of each channel.
- Override at launch with `OMNICODE_DESKTOP_UPDATE_URL` for a CDN-style feed. A
  build-time `OMNICODE_DESKTOP_PUBLISH_URL` changes where electron-builder
  uploads, and that host must serve the same files at the launch override.
- Channels come from the package version: `x.y.z` → stable (`latest`, checks
  every 4 h), `x.y.z-canary.*` → canary (`canary`, every 30 min), `-preview.` →
  no updates.
- A 404 for the channel YAML means no release has been published to that feed
  yet; manual checks report "up to date" and background checks log a warning.
  Other 404s (for example a missing installer) still surface as errors.
- `OMNICODE_DESKTOP_NOTES_BASE` points release-notes fetches at
  `<base>/binaries/<version>/changelog.{en,zh}.md`; the feed URL is used when the
  variable is unset.
- Auto-download is off by default and persisted in the desktop state. Downloaded
  updates install on quit (`autoInstallOnAppQuit`) or through Restart now.
- Rollout metadata (`publishedAt` + `rollout` batches in the channel YAML) is
  honored when present; missing or malformed metadata fails open. Manual checks
  bypass rollout.
- Downloads are range-parallel: `parallelDownload.ts` probes `Content-Range` and
  fetches 8 × 2 MiB ranges over separate session partitions (Chromium otherwise
  multiplexes every request over one HTTP/2 socket and the CDN throttles it per
  socket). It falls back to the stock single-stream download for servers that
  ignore ranges, files under 8 MiB, or `OMNICODE_DESKTOP_UPDATE_PARALLEL=0`.
  `electron-updater` still verifies the sha512 from the channel YAML afterwards.
- Design and acceptance criteria: `docs/plans/desktop-update-system.md`.

## Account and providers

- The managed OmniCode account provider is hidden for now
  (`MANAGED_AUTH_ENABLED` in the renderer's `managedAuth.ts`). Its OAuth/API
  hosts (`auth.omnicode.com`, `api.omnicode.com`/`.ai`) have no deployed DNS,
  so the flow cannot complete. The code is kept for when a backend exists.
- Custom providers (OpenAI, Responses, Anthropic, Google GenAI, Vertex AI, and
  an `omnicode`-typed gateway) remain available in Provider settings.

## Skills

- The desktop app skips the user-global `~/.agents/skills` root by default
  (`OMNICODE_USER_GENERIC_SKILLS=false`, set in `src/main/server.ts`). That
  path is the CLI/agent convention and can contain thousands of symlinked
  third-party skills; scanning and watching it delayed startup by ~25s on a
  real machine. `~/.omnicode/skills` and the project's `.agents/skills` still
  load. Launch with `OMNICODE_USER_GENERIC_SKILLS=true` to opt back in.

## Chat presentation

- The empty-session composer shows the OmniCode peek mascot half-hidden behind
  the composer card (`.empty-mascot`, 18px overlap). It only renders on the
  start page, not inside an active conversation.
- Read/Edit/Write tool rows and Glob/Grep file rows show the file-type icon
  next to the filename. Icons come from `public/material-icons`; the web Vite
  config serves that directory in dev and copies it into the renderer build.

## Settings

- Settings → **Skills**, **Subagents**, and **MCP** list the live catalogs.
- MCP rows expose `Enabled` and `Load tools on demand`. The latter writes
  `deferred: true` for that server: the server's tools are announced in the
  session but their schemas are not sent on every request; the model calls
  `select_tools` when it needs one. This works even for models that do not
  declare the dynamic-tool capability, and is the recommended setting for
  large servers such as a 250-tool reverse-engineering MCP server.

## Known limits

- Installers are unsigned; macOS notarization and Windows code signing remain
  release follow-ups.
- The native terminal/browser panels are the web build's stubs until they get
  their own bridge work.
