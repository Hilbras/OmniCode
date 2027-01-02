# 0026i — Web performance, security, tests, CI and documentation

Status: **implemented 2027-01-02** (WEB-21..WEB-23).

## Requirements

- R1. Heavy capabilities are split into lazy chunks: terminal/xterm via
  `defineAsyncComponent`, Shiki via dynamic `import('shiki')` with language
  aliasing, panel components via the panel host.
- R2. `apps/web/scripts/check-bundle.mjs` (`npm run web:budget`) enforces:
  initial JS ≤250 KiB gz, initial CSS ≤60 KiB gz, max chunk ≤500 KiB gz /
  ≤2 MiB raw, and zero `.map` files in `dist/`.
- R3. CI runs `npm run web:budget` after `npm run web:build`.
- R4. Bundle report prints max chunk names/sizes and dist totals (current:
  initial JS 117 KiB gz, CSS 11.7 KiB gz, dist 11 MiB with all Shiki optional
  language chunks; no single chunk over budget).
- R5. Virtual list windowing is covered by `tests/components_extra.test.ts`
  (small list renders all; large list renders an overscanned window).
- R6. Event projector uses copy-on-write and supports batched history replay;
  `chat.open` caps history loading at 5000 events / 10 pages.
- R7. Markdown/tool/file strings are escaped or sanitized by a DOM allowlist;
  scripts/iframes/styles/event handlers/unsafe URL schemes are stripped
  (`tests/markdown.test.ts` XSS corpus).
- R8. CSP and security headers are served by the daemon for hosted assets
  (`specs/0055`); no token in localStorage or logs; cookie mode omits bearer.
- R9. Accessible dialogs (`BaseModal` focus trap/Escape/focus restore, aria
  labels) and controls (aria-pressed/selected, status roles) are in place;
  existing a11y tests stay green.
- R10. Reduced-motion handling disables streaming caret animations, terminal
  cursor blink, smooth scrolling and transitions.
- R11. Path traversal in static hosting is rejected; files preview/edit and
  terminal input stay behind daemon grants/policy.
- R12. Client handles offline/network errors/invalid responses as typed
  `DaemonError`s and reconnects with cursor resync (`client_core.test.ts`).
- R13. `npm run web:lint` (Biome), `web:typecheck`, `web:test`, `web:build`,
  `web:e2e`, and `web:budget` are all green gates.
- R14. Vitest suites: existing 9 files (36 tests) plus `transcript_extra`,
  `markdown`, `keymap`, `client_core`, `components_extra` — 63 tests total.
- R15. Playwright: existing 3 chat/preferences/files specs plus
  `e2e/parity.spec.ts` right-dock shortcut/close spec (4 total); mock daemon
  CORS allows PUT for GUI-state persistence.
- R16. Daemon tests: `tests/web_assets.rs` (2), `tests/parity_routes.rs` (2),
  existing `models`/`auth`/`surfaces`/`terminals`/`search` suites green.
- R17. Docs: `docs/guides/web.md`, README, roadmap, changelog, AGENTS commands,
  specs 0055/0026d–i and `.tmp` tracker/memory/timing updated; docs site
  builds.
- R18. Capability matrix documents deferred surfaces: embedded browser engine,
  remote control tunnel, hosts/SSH, native desktop chrome/updater, and queue
  item dismissal.
