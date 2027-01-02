// One deterministic projector for session events (WEB-09), shared by live
// streaming and replay. `applyEvent` is pure: the same sequence produces the
// same state and the input is never mutated.

import {
  addToolCall,
  applyTodos,
  assistantEntry,
  closeStreaming,
  finishTool,
  IGNORED,
  lastRunningTool,
  num,
  payloadOf,
  pushNotice,
  text,
  toolEntry,
  tsOf,
  updateUsage,
} from './eventsHelpers';

export interface ToolCallView {
  toolCallId: string;
  name: string;
  args?: unknown;
  status: 'running' | 'ok' | 'error';
  output?: string;
  metadata?: unknown;
  structuredOutput?: unknown;
  truncated?: boolean;
  cached?: boolean;
  outputPath?: string;
}

export interface TurnView {
  role: 'user' | 'assistant' | 'tool';
  text: string;
  thinking?: string;
  tool?: ToolCallView;
  seq: number;
  streaming: boolean;
  ts?: number;
  hidden?: boolean;
  steered?: boolean;
  model?: string;
  error?: boolean;
}

export interface NoticeView {
  seq: number;
  kind: string;
  text: string;
  tone?: 'info' | 'warn' | 'error';
  ts?: number;
}

export interface TodoView {
  title: string;
  status: string;
}

export interface ChatState {
  entries: TurnView[];
  lastSeq: number;
  notice?: string;
  notices: NoticeView[];
  contextTokens?: number;
  usage?: { input: number; output: number; cacheRead: number; cacheWrite: number };
  todos: TodoView[];
  goal?: unknown;
  fileChanges: { turnSeq: number; path: string; op: string }[];
  turnDiffs: Record<number, unknown>;
  promptRunning: boolean;
  compactionRunning: boolean;
  lastOutcome?: string;
}

export function emptyChat(): ChatState {
  return {
    entries: [],
    lastSeq: 0,
    notices: [],
    todos: [],
    fileChanges: [],
    turnDiffs: {},
    promptRunning: false,
    compactionRunning: false,
  };
}

/** The generated `SdkEvent` shape (payload is any JSON object). */
export interface SdkEventLike {
  kind: string;
  seq: number;
  payload?: unknown;
  ts?: number | string;
}

export function applyEvent(current: ChatState, event: SdkEventLike): ChatState {
  const state: ChatState = {
    ...current,
    entries: current.entries.map((entry) => ({
      ...entry,
      ...(entry.tool ? { tool: { ...entry.tool } } : {}),
    })),
    notices: [...current.notices],
    todos: [...current.todos],
    fileChanges: [...current.fileChanges],
    turnDiffs: { ...current.turnDiffs },
  };
  const payload = payloadOf(event);
  const ts = tsOf(event);
  if (event.seq > state.lastSeq) state.lastSeq = event.seq;

  switch (event.kind) {
    case 'prompt_submitted': {
      closeStreaming(state);
      state.entries.push({
        role: 'user',
        text: text(payload.text),
        seq: event.seq,
        streaming: false,
        ts,
        hidden: payload.hidden === true,
      });
      if (payload.hidden !== true) state.promptRunning = true;
      return state;
    }
    case 'steer_delivered': {
      const textValue = text(payload.text);
      const last = state.entries.at(-1);
      if (!(last?.role === 'user' && last.text === textValue && last.steered)) {
        closeStreaming(state);
        state.entries.push({
          role: 'user',
          text: textValue,
          seq: event.seq,
          streaming: false,
          ts,
          steered: true,
        });
      }
      return state;
    }
    case 'assistant_delta':
    case 'thinking_delta':
    case 'thinking': {
      const entry = assistantEntry(state, event.seq, ts);
      if (typeof payload.text === 'string' && payload.text) {
        if (
          event.kind === 'assistant_delta' &&
          typeof payload.thinking === 'string' &&
          !payload.text
        ) {
          entry.thinking = `${entry.thinking ?? ''}${payload.thinking}`;
        } else if (event.kind === 'thinking_delta' || event.kind === 'thinking') {
          entry.thinking = `${entry.thinking ?? ''}${payload.text}`;
        } else {
          entry.text += payload.text;
        }
      }
      if (typeof payload.thinking === 'string' && payload.thinking) {
        if (typeof payload.text !== 'string' || !payload.text) {
          entry.thinking = `${entry.thinking ?? ''}${payload.thinking}`;
        }
      }
      return state;
    }
    case 'assistant_message': {
      const entry = assistantEntry(state, event.seq, ts);
      const body = text(payload.text);
      if (body) entry.text += body;
      const thinkingValue = text(payload.thinking);
      if (thinkingValue && !entry.thinking) entry.thinking = thinkingValue;
      if (typeof payload.model === 'string') entry.model = payload.model;
      entry.streaming = false;
      if (payload.usage !== undefined) updateUsage(state, payload);
      return state;
    }
    case 'tool_call': {
      closeStreaming(state);
      const calls = Array.isArray(payload.calls) ? payload.calls : [];
      for (const call of calls) {
        if (typeof call !== 'object' || call === null) continue;
        const row = call as Record<string, unknown>;
        addToolCall(state, event.seq, ts, text(row.id), text(row.name), row.args);
      }
      return state;
    }
    case 'tool_call_started': {
      closeStreaming(state);
      addToolCall(
        state,
        event.seq,
        ts,
        text(payload.tool_call_id) || text(payload.call_id),
        text(payload.tool_name) || text(payload.name),
        payload.args,
      );
      return state;
    }
    case 'tool_result':
    case 'tool_call_finished': {
      finishTool(state, payload, event.kind === 'tool_call_finished');
      return state;
    }
    case 'usage':
    case 'context_usage': {
      updateUsage(state, payload);
      return state;
    }
    case 'compaction_applied': {
      const summary = text(payload.summary) || text(payload.context_summary);
      const message = summary ? `compaction applied: ${summary}` : 'compaction applied';
      state.compactionRunning = false;
      pushNotice(state, event.seq, 'compaction', message, 'info', ts);
      return state;
    }
    case 'budget_reached': {
      const detail = text(payload.summary) || text(payload.limit) || text(payload.reason);
      pushNotice(state, event.seq, 'budget', `budget reached: ${detail}`, 'warn', ts);
      return state;
    }
    case 'goal_set':
    case 'goal_updated': {
      state.goal = payload.goal ?? null;
      const message = payload.goal ? 'goal updated' : 'goal cleared';
      pushNotice(state, event.seq, 'goal', message, 'info', ts);
      return state;
    }
    case 'todo_updated': {
      applyTodos(state, payload.todos);
      return state;
    }
    case 'file_changed': {
      const turnSeq = num(payload.turn_seq);
      const path = text(payload.path);
      if (path) {
        state.fileChanges = [
          ...state.fileChanges.filter((row) => !(row.turnSeq === turnSeq && row.path === path)),
          { turnSeq, path, op: text(payload.op) || 'modified' },
        ];
      }
      return state;
    }
    case 'turn_diff': {
      const turnSeq = num(payload.turn_seq);
      state.turnDiffs = { ...state.turnDiffs, [turnSeq]: payload.files ?? [] };
      return state;
    }
    case 'retry_scheduled': {
      const attempt = payload.attempt ?? payload.retry ?? '';
      const cls = text(payload.class) || text(payload.error_class);
      pushNotice(
        state,
        event.seq,
        'retry',
        `retrying (${String(attempt)})${cls ? `: ${cls}` : ''}`,
        'warn',
        ts,
      );
      return state;
    }
    case 'guard_stopped': {
      const reason = text(payload.reason);
      pushNotice(
        state,
        event.seq,
        'guard',
        `guard stopped: ${text(payload.guard)}${reason ? ` (${reason})` : ''}`,
        'warn',
        ts,
      );
      return state;
    }
    case 'skill_activated': {
      pushNotice(
        state,
        event.seq,
        'skill',
        `skill activated: ${text(payload.skill_name) || text(payload.name)}`,
        'info',
        ts,
      );
      return state;
    }
    case 'notify_user':
    case 'notify': {
      const message = text(payload.message) || text(payload.text) || text(payload.title);
      if (message) pushNotice(state, event.seq, 'notify', message, 'info', ts);
      return state;
    }
    case 'turn_finished': {
      closeStreaming(state);
      state.promptRunning = false;
      return state;
    }
    case 'session_undone': {
      closeStreaming(state);
      state.promptRunning = false;
      return state;
    }
    default:
      break;
  }

  // `note` carries many ad-hoc payloads; surface errors and state transitions
  // without flooding the transcript with bookkeeping notes.
  if (event.kind === 'note') {
    const error = text(payload.error);
    if (error) pushNotice(state, event.seq, 'error', error, 'error', ts);
    if (typeof payload.turn_outcome === 'string') {
      state.lastOutcome = payload.turn_outcome;
      if (payload.turn_outcome !== 'completed') {
        closeStreaming(state);
        state.promptRunning = false;
      }
      if (payload.usage !== undefined) updateUsage(state, payload);
    }
    if (typeof payload.plan_mode === 'boolean' && (payload.plan_entered || payload.plan_exited)) {
      pushNotice(
        state,
        event.seq,
        'plan',
        payload.plan_mode ? 'plan mode on' : 'plan mode off',
        'info',
        ts,
      );
    }
    if (payload.skill_activated && typeof payload.skill_activated === 'object') {
      const row = payload.skill_activated as Record<string, unknown>;
      pushNotice(
        state,
        event.seq,
        'skill',
        `skill activated: ${text(row.skill_name) || text(row.name)}`,
        'info',
        ts,
      );
    }
    if (payload.question_answered && typeof payload.question_answered === 'object') {
      const row = payload.question_answered as Record<string, unknown>;
      pushNotice(
        state,
        event.seq,
        'question',
        row.dismissed === true ? 'question dismissed' : 'question answered',
        'info',
        ts,
      );
    }
    return state;
  }

  if (IGNORED.has(event.kind)) return state;

  state.notice = `event ${event.kind}`;
  return state;
}

/** Apply a batch in order (replay from the daemon). */
export function applyEvents(state: ChatState, events: readonly SdkEventLike[]): ChatState {
  return events.reduce(applyEvent, state);
}
