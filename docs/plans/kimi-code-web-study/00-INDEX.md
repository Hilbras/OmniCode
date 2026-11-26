# Kimi Code web app — study corpus (source-only)

**Date:** 2026-11-23
**Subject:** `/mnt/sda3/work/projects.old/cli/kimi-code` (upstream, Moonshot AI)
**Rule:** no docs were read; every claim is from source (`.ts/.vue/.css/.json`) with `file:line`.
**Goal:** build a new OmniCode web app "like it".

## Reports in this folder

| # | File | Author | Scope |
|---|---|---|---|
| 00 | `00-INDEX.md` | lead | this index |
| 01 | `01-build-and-desktop-wiring.md` | subagent | web build variant, Electron main/IPC, CLI↔web serving, `apps/vis` contrast, packaging, dev workflow |
| 02 | `02-client-state-layer.md` | subagent | `app-client` stores, composables, panel framework, contracts, lib |
| 03 | `03-server-routes.md` | subagent | `kap-server` routes, WS surface, protocol schemas, middleware, ops |
| 04 | `04-renderer-ui.md` | subagent | `apps/desktop/src/renderer` shell, components, composables, lib, styling, i18n, desktop-vs-web |
| 05 | `05-ui-packages.md` | subagent | `app-ui`, `app-markdown`, `app-composer`, `app-components`, `app-i18n`, `vite-preset` |
| 06 | `06-transport-and-synthesis.md` | lead | client transport (`app-core/api`), protocol cross-map to OmniCode, build blueprint |

## One-paragraph orientation

The app is a **Vue 3 renderer** (`apps/desktop/src/renderer`, shared desktop+web build) over a **Fastify+ws daemon** (`packages/kap-server`), layered on **7 reusable UI packages** (`app-core`, `app-client`, `app-components`, `app-composer`, `app-markdown`, `app-ui`, `app-i18n`) that sit on a DI×Scope engine (`agent-core-v2`). Client talks REST (`/api/v1/**`, envelope `{code,msg,data,request_id}`) + a WebSocket (`/api/v1/ws`) for the live event stream. Build has two Vite configs sharing one root: `vite.renderer.config.ts` (desktop, `__KIMI_CODE_DESKTOP__=true`) and `vite.web.config.ts` (web, `false` + web-stubs + dev proxy). The daemon serves the built SPA via `routes/webAssets.ts` when `webAssetsDir` is set.

**Critical:** OmniCode's `packages/server` is the *same lineage* but its WS is **protocol v2** (`client_hello`/`subscribe_v2`/`ack`, `transcript.reset`/`transcript.ops`, seq/epoch cursors, terminal channels). Mine kimi for **UI/architecture/design-system/state patterns**; implement the **wire natively against OmniCode's protocol**. See `06-transport-and-synthesis.md` §9.

## UI deep-dive study (in progress)

A second, exhaustive pass — every section, button, animation, token, and interaction — lives under `./ui/`. See `./ui/00-INDEX.md`.
