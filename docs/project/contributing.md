---
title: Contributing
description: How to build, test and submit changes to OmniCode.
---

# Contributing

Thanks for helping improve OmniCode. The project values small, readable code and strict safety
invariants.

## Ground rules

1. **Small files** — one responsibility per file, ≤ ~400 lines. Split before growth.
2. **No legacy naming** — no old brand names; `node scripts/guard-legacy-naming.mjs` enforces it.
3. **Protocol is the source of truth** — event kinds, ids and versions live in `crates/protocol`;
   unknown kinds stay readable.
4. **Durable state through the kernel** — `wire.jsonl` is the truth; SQLite is rebuildable.
5. **No panics on IO/corruption** — use `thiserror` typed errors.
6. **Security constants live in one place** — pinned in `limits.rs` modules and test-covered.
7. **Rewrite, don't port** — new code should be better, faster and cleaner.
8. **Docs and push on every edit** — every change updates the affected docs (README, `docs/`) and is committed and pushed to GitHub.

## Build and test

```bash
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check

node scripts/check-project.mjs
node scripts/guard-file-size.mjs
node scripts/guard-legacy-naming.mjs
node scripts/guard-layering.mjs
node scripts/prompt_surface.mjs --check
cargo run -q -p omnicode -- sdk schema --check
cargo run -q -p omnicode -- daemon schema --check

# Or run the staged runner (npm run verify:full adds Rust + live e2e)
npm run verify
```

Optional tools (`cargo nextest`, `cargo deny`, `cargo audit`) are used when installed. See the
[Verification guide](verification.md) for the full matrix, live-daemon e2e prerequisites and CI jobs.

## Adding a feature

1. Write or update the spec under `specs/` (requirements `R1..Rn` plus tests).
2. Implement in the right crate following the layering (`crates/*/Cargo.toml` deps are checked).
3. Add focused tests near the code or under `crates/<crate>/tests/`.
4. Update the relevant docs under `docs/` and the CLI/TUI help if the surface changed.
5. Run the full gate list above.

## Docs

The documentation lives in the repository-root `docs/` directory and is rendered by the Astro
Starlight site in `apps/site`. Run `npm run site:dev` for a local preview and `npm run site:build`
for the static build.

## Commits and pull requests

- Keep commits focused and describe the behavior being changed.
- Reference the spec or task id when one exists.
- Include the tests you ran and their result.
- Do not commit secrets, local plan files or ignored directories.

## Security

Do not open public issues for security problems. Report them privately to the maintainers.
