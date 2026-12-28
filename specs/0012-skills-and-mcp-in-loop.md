# MCP + skills wired into the agent loop

Status: implemented 2026-12-23 (`crates/skills`, `crates/mcp`, `crates/agent`,
`crates/sdk`, `crates/tui`).

## Skills

- S1. **User skill roots** are `<home>/skills` (the OmniCode home is already
  `~/.omnicode`, so this is `~/.omnicode/skills`) and the generic
  `~/.agents/skills` (sibling of the OmniCode home), gated by
  `OMNICODE_USER_GENERIC_SKILLS=false` (old `USER_GENERIC_SKILLS_ENV`). The
  old double-nested `~/.omnicode/.omnicode/skills` path is gone. Project roots
  still walk up to `.git` (`<dir>/.omnicode/skills` then `<dir>/.agents/skills`).
- S2. `Catalog::model_listing(budget)` renders the system-prompt listing (old
  `getModelSkillListing`): `DISREGARD any earlier skill listings. Current
  available skills:`, grouped `### Project` / `### User` / `### Extra` /
  `### Built-in`, each `- name: description` + `When to use:` + `Path:`; over
  budget falls back to `- name (path)`; `disable-model-invocation` skills are
  excluded.
- S3. The SDK runtime puts the listing in the system prompt (`# Skills` +
  old section prose + `## Available skills`) via
  `plan::system_prompt_with_skills` and registers the `Skill` tool when any
  skill exists.
- S4. `Skill` tool calls return the activation record (`skill_activated`, now
  carrying `allowed_tools` / `disallowed_tools`); the agent loop emits a
  durable `skill_activated` event and arms a `SkillGrant`. While a grant is
  active the model is only offered the permitted tools (wildcards `*` /
  `prefix*` allowed) and any call outside the grant is refused with the old
  `enforceTool` copy (`Skill "x" does not permit the Y tool…`). A new
  unrestricted skill clears the grant; grants never outlive the turn.
- S5. TUI: durable `skill_activated` projects to the old skill card
  (`▶ Activated skill: <name>` with a dim args preview) and replays from the
  wire log.

## MCP

- M1. The SDK runtime reads `<home>/mcp.json` and connects every enabled server
  (`mcp` stdio transport) on the same short-lived runtime that runs the turn;
  connections are closed before that runtime shuts down.
- M2. Discovered tools are registered in the agent registry under
  `mcp__<server>__<tool>` (stable <=64-char naming), honouring
  `enabledTools`/`disabledTools`; they carry the server's schema/description,
  `readOnlyHint`, `SideEffect::External`, and a 50k output cap. Calls run
  through `McpClient::call_tool` with cancellation.
- M3. `deferred: true` servers register their tools as `Disclosure::Deferred`:
  hidden from the model until `SelectTools` activates them for the turn; a
  direct call before activation is refused with guidance.
- M4. `mcp.json` accepts both snake_case and the old camelCase keys
  (`toolTimeoutMs`, `inheritEnv`, `bearerTokenEnvVar`, …).
- M5. TUI tool cards decode `mcp__server__tool` to the old header
  `Using/Used <tool> · MCP/<server>`.
- M6. Connect failures are recorded as `note {phase:"mcp"}` and never fail the
  turn.
