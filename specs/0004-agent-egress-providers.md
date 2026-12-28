# OmniCode M1 slice 1 — egress, providers, agent loop (testable requirements)

Status: implemented 2026-12-22 (`crates/egress`, `crates/providers`, `crates/agent`, SDK runtime, CLI `prompt`, TUI prompt).

## Egress broker (`crates/egress`)

- E1. One outbound HTTP client over **rustls** (`reqwest`, no OpenSSL). `EgressPolicy::strict()` allows
  `https` only and refuses loopback/private/link-local/CGNAT targets (checked on the IP or DNS answer);
  `EgressPolicy::local()` allows `http` + private targets for local/dev endpoints.
- E2. URLs with embedded credentials are refused. Redirects are followed manually and **each hop** is
  re-validated; client headers are dropped on cross-origin redirect; max redirects enforced.
- E3. Response bodies are size-capped (`max_response_bytes`); non-2xx errors carry status + a body excerpt.
- E4. `post_sse` streams Server-Sent Events through an incremental decoder (`SseDecoder`) that handles
  CRLF, chunk splits inside multi-byte UTF-8, comments, multi-line `data:`, and `[DONE]`.
- E5. Credentials live in `<home>/credentials.json` (mode 0600 on unix). Key resolution: configured env
  var first, then the store.

## Providers (`crates/providers`)

- P1. Canonical types: `Message`/`Role`/`Block` (Text, Thinking, ToolCall, ToolResult), `ToolSpec`,
  `ModelRequest`, `StreamEvent` (TextDelta, ThinkingDelta, ToolCall, Usage, Done), `Usage`, `StopReason`.
- P2. Wires: `openai-chat` (`/chat/completions`), `openai-responses` (`/responses`), `anthropic`
  (`/v1/messages`), `google-genai` (`:streamGenerateContent?alt=sse`). Streaming tool-call deltas are
  assembled into complete calls; usage is parsed across vendor field names.
- P3. Auth styles: Bearer, `x-api-key` (Anthropic), `x-goog-api-key` (Google), custom header, none.
- P4. Builtin presets in old TUI order (cline, openrouter, opencode-zen, opencode-go, nvidia, nara,
  tokenharbor, openai, anthropic, gemini, grok, groq, qwen, minimax, deepseek, mistral, huggingface)
  with wire, endpoint, auth style/header, env var, console URL, key hint, excluded free-tier model
  patterns, protocol overrides and catalog provider; `preset()` accepts legacy aliases
  (`google-gemini`, `xai-grok`); `infer_wire` from provider id / base URL / model id.
- P4a. Base-URL validation (`parse_base_url`): http(s) only, no embedded credentials, plain http only on
  local hosts unless `OMNICODE_ALLOW_INSECURE_PROVIDER_HTTP=1`; id derivation (`derive_provider_id`) from
  hostname with collision suffixes; models.dev catalog + custom registry `api.json` parsers.
- P5. `/models` discovery across all wires.
- P6. Missing API key is a typed error (config category) naming the provider and env var.
- P7 is covered by `internal_on_off_effort_tokens_are_not_sent_on_the_wire`; the CLI must keep tokenrouter-compatible `off` configs working.

## Agent loop (`crates/agent`)

- A1. `run_turn` loops: model call → assemble response → emit deltas/assistant_message → execute tool calls
  in one conflict-aware batch (scheduler) → append tool-result blocks → repeat until no tool calls.
- A2. Permission policy: `manual` (read-only runs, rest asks), `auto` (read-only + session-side-effect runs,
  workspace/external asks), `yolo` (all run). `AllowSession` caches the grant for the rest of the turn.
  Denied/unapproved calls produce an error tool result fed back to the model, not a crash.
- A3. Step cap (`max_steps`, default 16) ends the turn with `max_steps` (stall guard).
- A4. Events emitted (SDK-ready): `assistant_delta`, `assistant_message` (text, thinking, usage, stop,
  tool_calls), `tool_call`, `tool_result`, `approval_requested`, `approval_decided`, `note`.
- A5. Every tool call's result (including unknown tool / not approved) is recorded so history replays.

## SDK runtime (`crates/sdk`)

- S1. `SessionHandle::prompt` runs the agent loop when a provider/model is configured (`config.toml` or
  credentials) and records every event on the wire log; otherwise keeps the M0 record-only path.
- S2. Provider resolution: `provider/model` alias or config default → base URL (config or preset), wire
  inference, auth style, API key (env or credential store), egress policy (strict unless
  `allow_private_network`).
- S3. Conversation history is rebuilt from the wire log: `prompt_submitted` → user, `assistant_message`
  → assistant blocks, `tool_result` → tool blocks, `session_undone` drops the last turn,
  `compaction_applied` replaces history with the summary.
- S4. Config errors (missing provider, missing key) record `prompt_submitted` + a `note` error and return
  a typed config error.
- S5. `HarnessOptions::with_cwd` selects the tool working directory.

## CLI + TUI

- C1. `omnicode prompt "<text>" [--model provider/model] [--session id]` runs one headless turn and
  prints the assistant text, tool calls/results, and wire seq.
- C2. TUI prompt submission runs the same SDK loop on a background worker and projects live events
  (`assistant_delta`, `assistant_message`, `tool_call`, `tool_result`, `approval_requested` /
  `approval_decided`, `note`) into the transcript, streaming text/thinking, an interactive approval page
  and cancel support — see `specs/0006-tui-live-motion.md`. With no provider configured it still records
  `prompt_submitted`, creates the session, and prints a notice to run `/provider`.
- C3. TUI provider catalog stores correct auth styles (Anthropic `api_key`, Google `custom_header`
  `x-goog-api-key`) and provider API keys are saved to the credential store (`<home>/credentials.json`).

## Out of scope for this slice

Real tool sandboxing (landlock/seccomp), shell AST policy, real MCP client connections in the TUI, daemon
channel. Next M1 slices. (Streaming-to-TUI rendering, cancel mid-turn and interactive approvals landed in
`specs/0006-tui-live-motion.md`.)
