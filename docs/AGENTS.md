# docs/ — Agent Guide

## Role

Repository documentation in three layers:

| Layer | Path | Purpose |
|---|---|---|
| Product manual | `docs/en/`, `docs/zh/` | Install, usage, configuration, reference, customization, architecture, quality. |
| Status and direction | `../FEATURES.md`, `../ROADMAP.md` | What exists, what is preview/experimental, and what comes next. |
| Historical records | `docs/plans/`, `docs/*-upgrade-plan*.md` | Dated designs and remediation records; not current product promises. |

`docs/release.md` owns versioning, Changesets, artifact checks, and publish
gates. `../README.md` is the repository entry point; the CLI README is the
npm-facing short form.

## Source of truth

- English is canonical. Every `docs/zh/<path>` needs `docs/en/<path>`, and the
  two keep the same structure and relative links.
- Do not invent a bilingual mirror for a document that never had one, and do not
  add a language tree on one side only.
- Do not duplicate package implementation detail; link the nearest `AGENTS.md`
  or package README instead.
- Do not copy generated manifests or reference tables that an owning script must
  produce. Link the generated file.
- Historical plans stay single-language unless explicitly asked; mark them with
  a status/date and link the current plan or code.

## Page contract

Every manual page starts with an H1, then a status block:

```markdown
> **Status:** current · **Last reviewed:** YYYY-MM-DD · **Audience:** …
> English is the canonical source. Start at the [manual index](../index.md); …
```

Use plain GitHub markdown. Avoid `::: tip` / `::: code-group` containers because
`scripts/build-docs.mjs` renders with plain `marked`. End substantial pages with
a short **Related** list of resolving links.

## Writing rules

- Verify commands, paths, flags, defaults, provider names, and tool names against
  the code before writing. Do not claim CI or test results from a plan.
- Give every plan a status, date, scope, and the packages/surfaces it changes.
- When a plan replaces another, link both and state the supersession.
- A behavior change documents the migration path, the new default, and the
  escape hatch.
- Prefer linking the owning source/test over copying signatures that will drift.
- Do not describe a deferred capability as shipped; use `FEATURES.md` statuses.

## Validation

```bash
pnpm docs:check      # links resolve; every zh page has an en source
pnpm check:project   # required docs, counts, index links, version coherence
pnpm check:guards    # full guard chain, including both of the above
```

`docs:check` validates structure and links, not prose freshness. A page can pass
while its content is stale; update the page when behavior changes.
`check:project` warns about English pages not linked from `docs/en/index.md`.
