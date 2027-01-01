// One deterministic reducer for session events, shared by live streaming and
// replay (spec 0026 R2/R9): `applyEvent(state, event)` is pure, so the same
// event sequence always produces the same state.

export interface ToolCallView {
  toolCallId: string;
  name: string;
  args?: unknown;
  status: 'running' | 'ok' | 'error';
  output?: string;
}

export interface TurnView {
  /** `user`, `assistant` or `tool` — drives the card style. */
  role: 'user' | 'assistant' | 'tool';
  text: string;
  thinking?: string;
  tool?: ToolCallView;
  seq: number;
  streaming: boolean;
}

export interface ChatState {
  entries: TurnView[];
  /** Highest `seq` applied, for replay cursors. */
  lastSeq: number;
  /** Latest model notice (compaction, goal, error…), rendered as a banner. */
  notice?: string;
  /** Tokens spent as reported by `usage` events, when present. */
  contextTokens?: number;
}

export function emptyChat(): ChatState {
  return { entries: [], lastSeq: 0 };
}

/** The generated `SdkEvent` shape (payload is any JSON object). */
export interface SdkEventLike {
  kind: string;
  seq: number;
  payload?: unknown;
  ts?: number | string;
}

function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

/** Find or open the streaming assistant entry. */
function assistantEntry(state: ChatState, seq: number): TurnView {
  const last = state.entries.at(-1);
  if (last && last.role === 'assistant' && last.streaming) return last;
  const entry: TurnView = { role: 'assistant', text: '', seq, streaming: true };
  state.entries.push(entry);
  return entry;
}

/** The tool card for `toolCallId`, if one was opened. */
function toolEntry(state: ChatState, toolCallId: string): ToolCallView | undefined {
  for (let i = state.entries.length - 1; i >= 0; i -= 1) {
    const tool = state.entries[i]?.tool;
    if (tool && tool.toolCallId === toolCallId) return tool;
  }
  return undefined;
}

function closeStreaming(state: ChatState) {
  const last = state.entries.at(-1);
  if (last) last.streaming = false;
}

/**
 * Apply one event. Unknown kinds are recorded as notices rather than dropped,
 * so a newer daemon never breaks the transcript.
 *
 * Pure: `state` is never mutated; the result is a new object with copied
 * entries (Vue reactivity and replay cursors depend on that).
 */
export function applyEvent(current: ChatState, event: SdkEventLike): ChatState {
  const state: ChatState = {
    ...current,
    entries: current.entries.map((entry) => ({ ...entry, tool: entry.tool && { ...entry.tool } })),
  };
  const payload =
    typeof event.payload === 'object' && event.payload !== null
      ? (event.payload as Record<string, unknown>)
      : {};
  if (event.seq > state.lastSeq) state.lastSeq = event.seq;
  switch (event.kind) {
    case 'prompt_submitted':
    case 'steer_delivered': {
      closeStreaming(state);
      state.entries.push({
        role: 'user',
        text: text(payload.text),
        seq: event.seq,
        streaming: false,
      });
      return state;
    }
    case 'assistant_delta':
    case 'assistant_message': {
      const entry = assistantEntry(state, event.seq);
      entry.text += text(payload.text);
      if (event.kind === 'assistant_message') entry.streaming = false;
      return state;
    }
    case 'thinking_delta':
    case 'thinking': {
      const entry = assistantEntry(state, event.seq);
      entry.thinking = `${entry.thinking ?? ''}${text(payload.text)}`;
      return state;
    }
    case 'tool_call_started': {
      closeStreaming(state);
      state.entries.push({
        role: 'tool',
        text: '',
        seq: event.seq,
        streaming: false,
        tool: {
          toolCallId: text(payload.tool_call_id),
          name: text(payload.tool_name) || text(payload.name),
          args: payload.args,
          status: 'running',
        },
      });
      return state;
    }
    case 'tool_call_finished':
    case 'tool_result': {
      const tool = toolEntry(state, text(payload.tool_call_id));
      if (tool) {
        tool.status = payload.is_error === true ? 'error' : 'ok';
        tool.output = text(payload.output) || text(payload.result);
      }
      return state;
    }
    case 'usage':
    case 'context_usage': {
      const tokens = payload.context_tokens ?? payload.tokens;
      if (typeof tokens === 'number') state.contextTokens = tokens;
      return state;
    }
    case 'compaction_applied':
    case 'budget_reached':
    case 'goal_updated': {
      state.notice = `${event.kind.replaceAll('_', ' ')}: ${text(payload.summary) || text(payload.goal)}`;
      return state;
    }
    case 'turn_started':
    case 'turn_finished':
    case 'log_sync':
    case 'session_created':
    case 'inbox_enqueued':
    case 'inbox_delivered':
    case 'execution_claimed':
    case 'execution_released':
    case 'note':
    case 'memory_updated':
    case 'hook_decision':
    case 'file_changed':
    case 'turn_diff':
    case 'file_restored':
      return state;
    default: {
      state.notice = `event ${event.kind}`;
      return state;
    }
  }
}

/** Apply a batch in order (replay from the daemon). */
export function applyEvents(state: ChatState, events: readonly SdkEventLike[]): ChatState {
  return events.reduce(applyEvent, state);
}
