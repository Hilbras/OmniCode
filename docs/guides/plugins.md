---
title: Plugins
description: Declarative plugins — manifests, install, contributions and slash commands.
---

# Plugins

Plugins package reusable OmniCode capabilities into installable units: skills,
agents, MCP servers, hook rules, slash commands and system-prompt instructions.
Plugins are **declarative only** — nothing executes at parse or install time.

## Manifest

A plugin is a directory with a manifest at either:

```
<plugin_root>/omnicode.plugin.json
<plugin_root>/.omnicode-plugin/plugin.json
```

The first wins when both exist. Example:

```json
{
  "name": "demo-plugin",
  "version": "1.0.0",
  "description": "Demo workflows",
  "engines": { "omnicode": ">=0.1.0" },
  "permissions": ["hooks", "commands", "mcpServers"],
  "skills": "./skills",
  "agents": "./agents",
  "commands": "./commands",
  "mcpServers": {
    "demo": { "command": "./bin/server", "args": ["--stdio"] }
  },
  "hooks": [
    { "event": "PreToolUse", "matcher": "Bash", "command": "./hooks/check.sh", "timeout": 5 }
  ],
  "instructions": ["Always run the tests.", "./EXTRA.md"]
}
```

| Field | Meaning |
| --- | --- |
| `name` | Required id, `[a-z0-9][a-z0-9_-]{0,63}` |
| `version` | Optional semver |
| `description`, `author`, `homepage`, `license`, `keywords` | Display metadata |
| `engines.omnicode` | Semver range checked against the host version (`0.1.0`) |
| `permissions` | Subset of `hooks`, `commands`, `mcpServers`; required for each surface used |
| `skills` | `./` directory (or list) containing `SKILL.md` subdirectories |
| `agents` | `./` directory (or list) of agent Markdown files |
| `commands` | `./` directory (or list) of Markdown command files |
| `mcpServers` | Map of MCP server configs (same schema as `mcp.json`) |
| `hooks` | Hook rules (same fields as `[[hooks]]`: `event`, `matcher`, `command`, `timeout`, `cwd`, `env`) |
| `instructions` | Inline strings or `./` file paths appended to the system prompt |

Executable fields `tools`, `apps`, `inject` and `bootstrap` are rejected. Any
unknown field is an error. Errors name the plugin id, manifest path and field.
A broken manifest contributes nothing and appears in diagnostics.

### Limits and path safety

- Every `./` path is canonicalized and must stay inside the plugin root; paths
  not starting with `./` and symlink escapes are rejected.
- Each instruction field is capped at 32 KiB; all enabled plugin instructions
  together are capped at 64 KiB per prompt (excess is skipped with a diagnostic).
- Command bodies are capped at 64 KiB; at most 128 command paths and 64 hooks
  per plugin.

## Installing and managing

Plugins are installed from a local directory into `<home>/plugins/managed/<id>/`
and recorded in `<home>/plugins/installed.json`. Installs and upgrades are
atomic (stage, swap, restore on failure).

In the TUI, `/plugins` opens the plugin manager:

| Key | Action |
| --- | --- |
| `↑`/`↓` or `j`/`k` | Move |
| `Space` | Enable / disable the selected plugin |
| `u` | Update from its original source directory |
| `d` then `y`/`n` | Remove (with confirmation) |
| `r` | Reload the list |
| `Esc` or `q` | Close |

Slash forms:

| Command | Description |
| --- | --- |
| `/plugins` | Open the plugin manager |
| `/plugins list` | List installed plugins (id, version, status, source) |
| `/plugins install <path>` | Install or upgrade from a local directory |
| `/plugins info <id>` | Show manifest summary, counts and command names |
| `/plugins enable <id>` / `disable <id>` | Toggle a plugin |
| `/plugins remove <id>` | Remove record and managed copy |
| `/plugins reload` | Re-read installed state and report diagnostics |

### Config enable/disable

```toml
[plugins]
enabled = ["demo-plugin"]   # when non-empty, only these are enabled
disabled = ["other"]        # always disabled (wins over enabled)
```

When `enabled` is empty the installed record's own enabled flag decides.

## Contributions

While enabled, a plugin contributes:

- **Skills** — directories added to the skill catalog with `SkillSource::Plugin`
  and the lowest priority (below user and project roots). Plugin skills are
  untrusted.
- **Agents** — directories scanned for agent Markdown files in the `plugin`
  scope (below user/project/extra/explicit).
- **MCP servers** — namespaced `<plugin>__<server>`; `./` command/cwd paths are
  resolved to absolute paths inside the plugin root.
- **Hooks** — rules run with the plugin root as default `cwd` and with
  `OMNICODE_PLUGIN_ROOT` and `OMNICODE_HOME` in the environment. They merge
  with config `[[hooks]]` and follow the same fail-open semantics.
- **Commands** — see below.
- **Instructions** — appended to the system prompt under `## Plugin: <id>`,
  tracked as the `plugins` instruction-delta source.

Disabling or uninstalling a plugin removes every contribution. Changes take
effect in new sessions (or after `/plugins reload`).

## Plugin slash commands

Command files are Markdown with optional YAML frontmatter:

```markdown
---
description: Pull and summarize a stock's latest financials
---

Pull the latest financials for $ARGUMENTS and summarize revenue and risks.
```

- A `commands` directory is scanned recursively for `.md` files; a single `.md`
  path registers just that file.
- `name` defaults to the path relative to the plugin root (without `.md`), for
  example `commands/frontend/component.md` becomes `frontend/component`.
- `description` defaults to the first non-empty body line (truncated to 240
  characters) or `No description provided.`
- Commands are registered as `<plugin>:<command>` and appear in the slash
  completion popup.
- `$ARGUMENTS` is replaced with what you type after the command; if the body
  has no placeholder, arguments are appended as `ARGUMENTS: <text>`.

## Security model

- No code executes at manifest parse or install time.
- Paths cannot escape the plugin root (canonicalized check).
- Plugin hooks and MCP servers go through the existing hook runner and MCP
  policy/path checks; plugin MCP tools still require approval per policy.
- Plugin agents cannot override builtins without `override: true`, and plugin
  skills are untrusted.
- A `[policy]` `plugin.use` deny removes every contribution of that plugin
  (skills, agents, MCP servers, hooks, commands and instructions).
- Plugin commands are explicit user-invoked prompts only.
