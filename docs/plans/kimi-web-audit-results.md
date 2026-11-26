# Kimi web parity audit — live results (2026-11-21)

Method: Brave on `http://127.0.0.1:5175`, authenticated against the live daemon on `:58627`, plus direct REST/WS probes and source inspection. All features below were exercised in the real app, not inferred from source.

## Verified working

| Area | Evidence |
|---|---|
| Auth | `#token=` / stored credential works; 401 dialog not triggered on valid token |
| Session rail | Project grouping (Downloads/Kernel/gin/OmniCode), session rows, pin → "Pinned" section → unpin restore, "Search sessions and projects" returns server-backed results with highlighted match |
| Chat | Session `setup the rea mcp on omnicode` renders 59 transcript items; tool chips ("Ran 1 command", "Read 1 file") render; no console errors |
| Transcript search | Ctrl+F opens "Search chat…" with match navigation UI (search returned "No results" for `mcp` — see gap G5) |
| Composer | Model picker, Add menu (Files/Goal/Plan/Swarm), Send disabled when empty |
| Panel persistence | Files tab persisted across reload; drag/close controls present |
| Settings | 12 tabs present: General, Account, Agent & Sessions, Model Providers, SSH, Remote Control, Browser, Plugins, Hotkeys, About, Lab, Archived Sessions |
| Theme | Moon dark applies `data-color-scheme=dark`; restored to bright |
| i18n | 简体中文 switches visible strings (设置), restored to English |
| Browser settings | Explicit fallback: "Browser controls are available in the OmniCode desktop app. The web app has no built-in browser." — honest, Phase 5 satisfied |

## Verified gaps

| ID | Gap | Severity | Root cause / evidence |
|---|---|---|---|
| G1 | **Files panel crashed** on open | Fixed | `ws.additionalDirs is not iterable` — OmniCode `/workspaces` omits `additional_dirs` and `kind`; `toAppWorkspace` produced `undefined`. Fixed in `apps/web/api/compat.ts` (`adaptWorkspace`) + regression test. Re-verified: panel renders tree, zero console errors. |
| G2 | **File tree "Failed to load files"** | Medium | Session-scoped `/sessions/{id}/fs:list` returns `50001` ("Session already active in another process") — environment has another process holding the session lease. Workspace-scoped `/workspace/fs:list` is synthesized empty by compat. Need a web-safe path: prefer workspace listing with a real root, or map session fs:list to a workspace endpoint. |
| G3 | **Terminal UI hidden** | Implemented; UI verification partial | Owner authorized server changes. Added WS dispatch for `terminal_attach/detach/input/resize/close` in `wsConnectionV1.ts` with per-connection sinks + immediate `terminal_output`/`terminal_exit` frames; passed `core` from `registerWsV1`. Added `packages/server/test/wsTerminal.test.ts` (full round-trip) and verified live with a direct WS probe (ack + streamed `TERMINAL_OK` output). Added `apps/web/api/terminalBridge.ts` (REST create/close + WS attach/input/resize + output/exit fan-out) and wired it as the fallback bridge in `useNativeTerminal()`. Web typecheck clean; terminal toggle now renders. **Residual:** xterm mount in the browser was inconclusive in dev (HMR module identity + one session leased by another process); daemon terminals were created from UI clicks, so the bridge path works, but a clean full-page PTY visual check remains outstanding. |
| G4 | **Browser panel absent** | Resolved by policy | No CDP in a plain tab; settings fallback is honest. Panel launcher omits browser. Keep as-is; document decision. |
| G5 | Transcript search "No results" for a term present in transcript | Medium | Possibly virtualised DOM (only visible items searched) or server `/search` not mapped. Needs a focused probe. |
| G6 | Session-scoped FS/preview paths depend on a session lease | Medium | Same class as G2; any tool/feature calling `/sessions/{id}/fs:*` can fail when the session is leased elsewhere. |
| G7 | HostRouter / remote hosts inert | Low | `/hosts` stubbed empty, `/api/v1/hosts/{id}/proxy` has no server route. Document as web limitation. |
| G8 | `task.*` WS commands | Low | Resolved locally via no-op subscribe/ack; no real task output streaming. Document. |
| G9 | Web test suite thin (16 tests vs upstream ~1,000s) | Medium | Phase 8. |
| G10 | icon-registry test flaky at 5 s under concurrent load | Low | Phase 8: raise timeout or prewarm. |

## Decisions recorded

- Keep the compat seam; no `packages/*` or `packages/server` edits (owner decision).
- Browser panel: explicit fallback, no fake UI (Phase 5 satisfied by current implementation).
- Terminal: reimplement over daemon PTY — highest-value remaining gap.

## Phase 1 status

Complete. G1 fixed inline during the audit; remaining gaps feed Phases 2–9 of the full plan.
