## Summary

<!-- What changed and why. -->

## Checks

- [ ] `cargo test --workspace`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo fmt --all --check`
- [ ] Guards: `node scripts/guard-file-size.mjs`, `guard-legacy-naming.mjs`, `guard-layering.mjs`, `prompt_surface.mjs --check`
- [ ] `cargo run -q -p omnicode -- sdk schema --check`
- [ ] Docs updated (`README.md` / `docs/`) if behavior changed

## Notes

<!-- Screenshots, follow-ups, or context. -->
