# 0051 — Permission policy algebra & policy statements

Status: **0051a implemented 2026-12-29** — composable policy algebra,
explicit-only actions, wildcard resources and case-aware path matching are in
place; `decide_call`/`preview_call` compose through the algebra with unchanged
visible behavior. **0051b planned** — policy statements (`[policy]`/managed
delivery), layer precedence across config documents and provider/tool/MCP/
skill/plugin/websearch gates.

Behavior reference: opencode `packages/core/src/permission/policy.ts` and
`packages/core/src/util/wildcard.ts` (rewritten in Rust, not ported).

## Requirements

### 0051a — Permission policy algebra + case-aware path matching

- R1. Algebra types (`crates/agent/src/policy_algebra.rs`, re-exported from
  `omnicode_agent`): `PolicyEffect {Allow, Ask, Deny}` (`as_str`/`parse`),
  `PolicyRule {effect, action, resource}` (constructors `new`/`allow`/`ask`/
  `deny`), and
  `Policy = Rules(Vec<PolicyRule>) | Override{base, next} | Fallback{base, secondary}`.
  - `Rules`: ordered rules, last match wins; no matching rule yields the
    default rule `{action: <requested>, resource: "*", effect: Ask}`.
  - `Override`: `next` is the higher-precedence layer (defaults → agent →
    session); an evaluated match in `next` wins, otherwise `base` applies.
    `override_with(rules)` / `override_policy(base, next)` flatten adjacent
    pure rule layers into one `Rules` list (last-match-wins equivalent); empty
    layers are identity elements.
  - `Fallback`: evaluates `base` first; a `base` result that is `Deny` or
    `Allow` is preserved unchanged. Only when `base` is `Ask` or unmatched does
    `secondary` settle the result (secondary's `Allow`/`Deny`/`Ask` applies,
    else the base match is kept). Empty sides collapse to the non-empty side.
  - `evaluate`/`evaluate_with` return the matching `PolicyRule` (or the default
    ask rule); `evaluate_all`/`evaluate_all_with` combine multiple resources
    under the lattice `Deny > Ask > Allow` (empty resource list → `Allow`).
- R2. Wildcards & explicit-only actions (`crates/agent/src/policy_algebra.rs`):
  - `wildcard_match(input, pattern, ignore_case)` supports `*` (any sequence)
    and `?` (one character); both sides normalize `\` to `/` (Windows paths
    match forward-slash rules) and ASCII lowercase under case-insensitive
    matching.
  - Action matching rejects non-exact allow patterns for `EXPLICIT_ACTIONS`
    (`artifact_publish`): wildcard allows (`*`, `artifact_*`) do not grant it
    (they yield the default `Ask`); an allow rule whose `action` equals the
    explicit action grants it; deny/ask wildcard patterns still apply and win
    by last-match-wins order. Non-explicit actions are unaffected.
- R3. Case-aware path matching (`crates/tools/src/path_policy.rs`,
  `crates/agent/src/policy_algebra.rs`): path actions are
  `external_directory`, `read`, `edit` (`PATH_ACTIONS`, `is_path_action`).
  `ignores_case(action, resource, options)`:
  - Non-path actions ignore `case_insensitive`/machine options and follow the
    host platform default (`true` on Windows, `false` otherwise).
  - Windows paths ignore case on every host and for every path action:
    drive-rooted (`C:/…`, `C:\…`), UNC (`//server/…`, `\\server\…`), and
    namespaced forms (`local:`, machine-name, `wrk_…:`) whose tail is a
    Windows path (`is_windows_path_like`/`is_windows_path_rest`).
  - POSIX workspace sandboxes (`wrk_…:/…`) stay case-sensitive on every host;
    Windows tails inside them still ignore case.
  - Machine-prefixed POSIX paths (`machine:/…`, `mac:/…`, `gpu:/…`) with a
    machine path tail (`/…` not `//`, `~`, drive path, `\`, `*`) consult
    `EvaluateOptions.machine_case_insensitive` first (per-machine OS case
    insensitivity when known), then `EvaluateOptions.case_insensitive`, then
    the host OS default (case-insensitive on macOS/Windows). Non-path tails
    (`mac:v2/…`) do not consult the machine hook.
  - Unprefixed paths use `EvaluateOptions.case_insensitive` when set, else the
    host OS default. `local:` paths behave like unprefixed POSIX paths unless
    their tail is a Windows path.
  - Helpers exported from `omnicode_tools::path_policy`: `PATH_ACTIONS`,
    `is_path_action`, `path_namespace`, `is_workspace_sandbox_id`,
    `is_windows_path_rest`, `is_windows_path_like`, `is_machine_path_rest`.
- R4. `decide_call` refactor (`crates/agent/src/policy.rs`): hard-deny checks
  still return `Deny` first (path and Bash token hard denies). The remaining
  decision is built as an algebra policy:
  - action = tool name, resource = `action_fingerprint(tool, args)`;
  - base `Rules` layer: mode table result (`permission_for`: manual/auto/yolo,
    ExitPlanMode, builtin read-only vs MCP/plugin, tool side effects) as a
    `PolicyRule` with resource `"*"`;
  - non-yolo path/safety `Allow`→`Ask` escalations become an `Override` layer
    for sensitive files, outside-workspace writes, and unrestricted
    workspace-side-effect tools (skipped when the base is `Deny`);
  - saved session approvals become a `Fallback` layer with an exact
    `allow` rule for the approved fingerprint(s) — it settles `Ask` only and
    can never override a `Deny` (including hard denies) or an `Allow`;
  - the evaluated effect maps back to `CallDecision` with the same visible
    reasons as before (`sensitive file '…'`, `write outside the workspace:
    '…'`, `<tool> has unrestricted file access`, `tool '…' is denied by
    policy`, otherwise `Ask` with no reason).
  `preview_call` is the side-effect-free wrapper returning the same decision
  through the same algebra.
- R5. Tests: `crates/agent/tests/policy_algebra.rs` (rules last-match/
  wildcards/default ask; override layers defaults→agent→session + flattening/
  identity; fallback ask-only settlement preserving allow/deny and empty
  collapse; explicit-only `artifact_publish` truth table; `evaluate_all`
  lattice; path case matrix for `C:/`, `C:\`, `//server`, `\\server`,
  `win:`/`local:`/`wrk_…:` prefixes, POSIX sandbox case-sensitivity across all
  three path actions, unprefixed case options and machine hook `mac`/`box`/
  `unknown`/`mac:v2`; `decide_call`/`preview_call` behavior table including
  modes, sensitive/outside/all-access escalation, session approval fallback
  and hard-deny preservation), `crates/tools/tests/path_case.rs` (path action
  list, Windows path/namespace/machine-tail/workspace-id helpers), existing
  `crates/agent/tests/path_policy.rs` and `crates/agent/src/policy.rs` unit
  tests unchanged and green.

### 0051b — Policy statements + managed/org delivery (planned)

- Statements `{effect: allow|deny, action, resource}` for `provider.use`,
  `tool.use <perm-action>:<resource>`, `integration.connect`,
  `integration.use <id>#<account>`, `mcp.use`, `skill.use`, `plugin.use`,
  `websearch.use`; wildcard match; last match wins; user overrides repo,
  managed/org overrides both; `tool.use` never grants permission (only gates);
  policy separate from config/credentials; legacy `enabled_providers`/
  `disabled_providers` migrated to statements; delivery via config tier +
  managed/org; evaluation hooked into provider/tool/MCP/skill/plugin/websearch
  gates.
- Tests: order within/across layers including managed; `tool.use` never turns
  ask→allow; legacy migration; gate tests for each action.
