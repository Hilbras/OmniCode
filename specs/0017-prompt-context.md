# Prompt & context assembly

Status: implemented 2026-12-25 (`crates/prompt`, `crates/config/src/identity.rs`,
`crates/sdk/src/{prompt_runtime,plan,runtime,btw,compaction_env}.rs`).

Old reference (behavior only): `packages/engine/src/app/agentProfileCatalog/system.md`,
`packages/engine/src/agent/{agentsMdReminder,reminder,prompt}/`, `agent/contextMemory/`.

## Goal

Build one deterministic, layered system prompt from workspace context, replacing the minimal
v2 prompt with the old context contract: identity, style, tool use, coding, working principles,
context management, environment, project AGENTS.md, skills, plugin sections, and `SYSTEM.md`
override — all template-driven and cache-stable.

## Crate `crates/prompt`

- `templates.rs`: `render(template, vars)` replaces `${name}` (`[A-Za-z0-9_]+`) only; unknown vars stay
  verbatim; bare `$` is never special; an unclosed `${` is copied literally.
- `identity.rs` → `text/identity.md`: product identity (`${product_name}`).
- `style.rs` → `text/style.md`: communicating with the user, final-answer rules
  (`${reply_style_guide}`, `${notify_user_guidance}` placeholders default empty).
- `tools_guide.rs` → `text/tools_guide.md`: dedicated tools first, parallel calls, denial semantics,
  `<system-reminder>` authority.
- `coding.rs` → `text/coding.md`: match surrounding code, comment discipline, dependency check, docs sweep.
- `behavior.rs` → `text/{risky,autonomy,delivery}.md`: risky actions, autonomy/persistence, delivering work.
- `context_management.rs` → `text/context_management.md`: compaction summary framing and transient-state rule.
- `environment.rs`: OS/shell/cwd/cwd-listing/additional-dirs section (`text/environment.md`), UTC date
  formatting, shell detection, bounded cwd listing (VCS metadata and sensitive names skipped).
- `agents_md.rs`: project AGENTS.md discovery (cwd upward to the nearest `.git` root; cwd only when no
  git root), per-file 32 KiB / total 64 KiB caps, lossy UTF-8, blake3 content hashes, reference-data
  framing via `text/project.md`.
- `system_md.rs`: load `$OMNICODE_HOME/SYSTEM.md` (≤64 KiB) and render it as the prompt template
  (supports `${base_prompt}`, `${skills_section}`, `${plugin_sections}`, `${memory_guidance}`,
  `${cwd}`, `${cwd_listing}`, `${os}`, `${shell}`, `${date}`, `${model}`, `${additional_dirs_section}`,
  `${agents_md}`, `${product_name}`, `${product_slug}`, `${role_additional}`, `${reply_style_guide}`,
  `${notify_user_guidance}`).
- `reminders.rs`: `<system-reminder>` wrapper and date reminder text (`The current date is YYYY-MM-DD.`).
- `assemble.rs`: `PromptInput` → `SystemPrompt { system, cache_prefix_hash }`; fixed section order
  (identity → style → tools → memory guidance → coding → behavior → context management → environment →
  project → skills section → plugin sections), SYSTEM.md override, blake3 hash of the final text,
  `SystemPrompt::with_appended(tail)` recomputes the hash.
- `skills` section text pins the old `# Skills` + prose + `## Available skills` listing shape.

## Config (`crates/config/src/identity.rs`)

- `[identity]`: `name` (default `OmniCode`) and `slug` (optional; derived from name when unset).
- Env overrides `OMNICODE_IDENTITY_NAME` / `OMNICODE_IDENTITY_SLUG`; non-empty env wins, blank ignored.
- Slug normalization: lowercase, non-alphanumeric runs → `-`, trimmed; empty name falls back to `OmniCode`.
- Added to `Config`, `Default`, `merge` (global/project take values; managed wins wholesale).

## SDK wiring

- `crates/sdk/src/prompt_runtime.rs`: `system_prompt_for(handle, config, cwd, model, plan_mode,
  plan_file, skills_listing)` builds `PromptInput` from resolved identity and calls `assemble`;
  appends the plan-mode reminder (`PLAN_MODE_REMINDER` + `Plan file: …`) after the base prompt.
- `plan::system_prompt` / `plan::system_prompt_with_skills` delegate to `omnicode_prompt::assemble`
  (existing public API and tests preserved); `plan.rs` keeps only plan-mode helpers.
- `runtime.rs`: uses the new system prompt builder; injects a date reminder as a `<system-reminder>`
  user message on the first turn of a session and whenever the UTC date of the previous event differs
  from today (the current prompt's own event is excluded from the "previous" check).
- `btw.rs` / `compaction_env.rs`: keep using the delegated `plan::system_prompt*` (now richer).

## Requirements

- R1. The default prompt contains identity, style, tool guide, coding, working principles, context
  management and environment sections in fixed order (`prompt_sections_are_ordered_and_stable`).
- R2. AGENTS.md files from cwd to the nearest git root are included root-first with reference-data
  framing; missing files omit the section; non-git cwd reads only its own AGENTS.md
  (`agents_md_discovery_*`).
- R3. AGENTS.md size caps per file (32 KiB) and total (64 KiB) truncate with a marker; hashes are
  blake3; unreadable/non-UTF-8 files do not panic (`agents_md_caps_and_lossy`).
- R4. SYSTEM.md overrides the prompt; template vars substitute; unknown vars stay verbatim; bare `$` is
  literal; `${base_prompt}` embeds the default prompt (`system_md_*`).
- R5. Missing context var renders empty; all documented vars are available (`template_vars_table`).
- R6. Date reminder is produced on first turn and on date change, not within the same date
  (`date_reminder_*` in prompt + SDK runtime).
- R7. cwd listing is bounded (50 entries + `… (N more entries)`), sorted, skips `.git`/`.hg`/`.svn`
  and sensitive names (`.env*`, `id_rsa`, `id_ed25519`, `*.pem`, `*.key`) (`cwd_listing_*`).
- R8. Prompt cache prefix hash is stable for identical inputs, changes when a prompt input changes, and
  `with_appended` recomputes it; plan reminder is appended after the base prompt
  (`cache_prefix_hash_is_stable`, `appended_tail_changes_hash`).
- R9. Skills section appears only when a listing is present and keeps `# Skills` / `## Available skills`;
  plugin sections appear only when set (`skills_and_plugin_sections_optional`).
- R10. `[identity]` config defaults, env overrides, slug derivation, merge/managed behavior and
  unknown-field rejection (`crates/config/tests/config.rs`).
- R11. SDK runtime sends the assembled prompt (including AGENTS.md / SYSTEM.md when present) to the
  model and injects a date reminder only when due (`crates/sdk/tests/prompt.rs`).
- R12. Layering: `prompt` is a leaf crate (only `blake3`); `sdk` depends on it; guard passes.
