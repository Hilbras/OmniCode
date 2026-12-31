---
title: Skills
description: SKILL.md discovery, trust, progressive catalog, activation and lock files.
---

# Skills

Skills are reusable instruction packages the model can activate on demand. A skill is a directory
containing `SKILL.md` with YAML frontmatter and a body.

## Format

```markdown
---
name: review-pr
description: Review a pull request for correctness, tests and security.
---

# Review PR

1. Read the diff...
```

Constraints: names are normalized (kebab-case), descriptions are capped at 1024 characters and
bodies at 100,000 bytes. Name/directory mismatches, invalid frontmatter and unsupported types are
reported as typed errors.

## Discovery roots

Skills are discovered from these roots, highest priority first:

| Priority | Root | Source |
| --- | --- | --- |
| 300+ | Configured extra roots | `Extra` |
| 200+ | `<dir>/.omnicode/skills` while walking up to `.git` | `Project` |
| 199+ | `<dir>/.agents/skills` while walking up to `.git` | `Project` |
| 100 | `<home>/skills` (`~/.omnicode/skills`) | `User` |
| 90 | `~/.agents/skills` (unless `OMNICODE_USER_GENERIC_SKILLS=false`) | `User` |

Project roots are only included when the workspace is trusted. A folder that is not trusted
activates nothing from the project. Headless CLI entry points (`omnicode prompt`, `sdk serve`,
`session compact`/`revert`) read the same `<home>/trust.json` record as the TUI; an untrusted
folder activates no project roots. When no `.git` marker exists on the parent chain, only the
workspace directory itself is scanned (never shared parents such as `/tmp` or `/`).

## Trust

Each skill carries a trust label (`trusted` / `untrusted`). Project, plugin and community bodies
are wrapped as untrusted when activated. Same-priority name clashes with different content are
refused as ambiguous rather than silently shadowed.

## Catalog and activation

The catalog lists skills and renders a prompt block within a token budget (default 6000). The model
activates a skill through the `Skill` tool (or the TUI/user can invoke it), which returns the
rendered skill body with the given arguments. A skill can disable model invocation; it is then
user-triggered only.

## Commands

```bash
omnicode skills list --cwd .
omnicode skills prompt --cwd . --budget 6000
```

In the TUI, `/skills` opens the skill browser.

## Scanning and locks

`omnicode_skills::scan` scans skill directories for suspicious content and returns findings. Lock
files (`LockFile`) record skill identities for reproducible discovery. `omnicode_skills::parse_skill`
and `parse_skill_dir` are the parser entry points used by tests and tooling.
