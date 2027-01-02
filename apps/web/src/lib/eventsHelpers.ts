// Helper functions for the transcript projector (split out of events.ts to
// keep each module under the repository line limit).

import type {
  ChatState,
  NoticeView,
  SdkEventLike,
  TodoView,
  ToolCallView,
  TurnView,
} from './events';

export function text(value: unknown): string {
  return typeof value === 'string' ? value : '';
}

export function num(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

export function payloadOf(event: SdkEventLike): Record<string, unknown> {
  return typeof event.payload === 'object' && event.payload !== null
    ? (event.payload as Record<string, unknown>)
    : {};
}

export function tsOf(event: SdkEventLike): number | undefined {
  if (typeof event.ts === 'number') return event.ts;
  if (typeof event.ts === 'string') {
    const parsed = Date.parse(event.ts);
    return Number.isFinite(parsed) ? parsed : undefined;
  }
  return undefined;
}

export function assistantEntry(state: ChatState, seq: number, ts?: number): TurnView {
  const last = state.entries.at(-1);
  if (last && last.role === 'assistant' && last.streaming) return last;
  const entry: TurnView = { role: 'assistant', text: '', seq, streaming: true, ts };
  state.entries.push(entry);
  return entry;
}

export function toolEntry(state: ChatState, toolCallId: string): ToolCallView | undefined {
  for (let i = state.entries.length - 1; i >= 0; i -= 1) {
    const tool = state.entries[i]?.tool;
    if (tool && tool.toolCallId === toolCallId) return tool;
  }
  return undefined;
}

export function lastRunningTool(state: ChatState): ToolCallView | undefined {
  for (let i = state.entries.length - 1; i >= 0; i -= 1) {
    const tool = state.entries[i]?.tool;
    if (tool && tool.status === 'running') return tool;
  }
  return undefined;
}

export function closeStreaming(state: ChatState): void {
  for (let i = state.entries.length - 1; i >= 0; i -= 1) {
    const entry = state.entries[i];
    if (entry?.role === 'assistant' && entry.streaming) {
      entry.streaming = false;
      return;
    }
  }
}

export function pushNotice(
  state: ChatState,
  seq: number,
  kind: string,
  message: string,
  tone?: NoticeView['tone'],
  ts?: number,
): void {
  const notice: NoticeView = { seq, kind, text: message, ts };
  if (tone) notice.tone = tone;
  state.notices = [...state.notices, notice];
  if (kind !== 'goal' && kind !== 'todo') state.notice = message;
}

export function addToolCall(
  state: ChatState,
  seq: number,
  ts: number | undefined,
  id: string,
  name: string,
  args: unknown,
): void {
  const existing = toolEntry(state, id);
  if (existing) {
    existing.name = name || existing.name;
    existing.args = args ?? existing.args;
    return;
  }
  state.entries.push({
    role: 'tool',
    text: '',
    seq,
    streaming: false,
    ts,
    tool: { toolCallId: id, name, args, status: 'running' },
  });
}

export function finishTool(
  state: ChatState,
  payload: Record<string, unknown>,
  legacy: boolean,
): void {
  const id = text(payload.call_id) || text(payload.tool_call_id);
  const tool = (id ? toolEntry(state, id) : undefined) ?? lastRunningTool(state);
  if (!tool) return;
  tool.status = payload.is_error === true ? 'error' : 'ok';
  tool.output = text(payload.output) || text(payload.result);
  if (payload.metadata !== undefined) tool.metadata = payload.metadata;
  if (payload.structured_output !== undefined) tool.structuredOutput = payload.structured_output;
  if (payload.truncated === true) tool.truncated = true;
  if (payload.cached === true) tool.cached = true;
  if (typeof payload.output_path === 'string') tool.outputPath = payload.output_path;
  if (legacy && !tool.name) tool.name = text(payload.tool_name);
}

export function updateUsage(state: ChatState, payload: Record<string, unknown>): void {
  const tokens = payload.context_tokens ?? payload.tokens;
  if (typeof tokens === 'number') state.contextTokens = tokens;
  const usage = payload.usage;
  if (typeof usage === 'object' && usage !== null) {
    const raw = usage as Record<string, unknown>;
    state.usage = {
      input: num(raw.input_tokens),
      output: num(raw.output_tokens),
      cacheRead: num(raw.cache_read_tokens),
      cacheWrite: num(raw.cache_write_tokens),
    };
    if (state.contextTokens === undefined) {
      const total =
        state.usage.input + state.usage.output + state.usage.cacheRead + state.usage.cacheWrite;
      if (total > 0) state.contextTokens = total;
    }
  }
}

export function applyTodos(state: ChatState, raw: unknown): void {
  if (!Array.isArray(raw)) return;
  state.todos = raw
    .map((item) => {
      if (typeof item !== 'object' || item === null) return undefined;
      const row = item as Record<string, unknown>;
      const title = text(row.title) || text(row.content);
      if (!title) return undefined;
      return { title, status: text(row.status) || 'pending' };
    })
    .filter((item): item is TodoView => item !== undefined);
}

export const IGNORED = new Set([
  'turn_started',
  'turn_finished',
  'log_sync',
  'session_created',
  'session_renamed',
  'session_forked',
  'session_moved',
  'session_reverted',
  'inbox_enqueued',
  'inbox_delivered',
  'execution_claimed',
  'execution_released',
  'note',
  'memory_updated',
  'hook_decision',
  'file_changed',
  'turn_diff',
  'file_restored',
  'approval_requested',
  'approval_decided',
  'question_requested',
  'question_answered',
  'retry_scheduled_ignored',
  'reminder_injected',
  'instructions_updated',
  'compaction_started',
  'compaction_completed',
  'compaction_cancelled',
  'agent_spawned',
  'agent_completed',
  'agent_failed',
  'task_created',
  'task_updated',
  'task_completed',
  'cron_created',
  'cron_fired',
  'cron_deleted',
  'automation_created',
  'automation_updated',
  'automation_deleted',
  'automation_outcome',
  'swarm_mode_enter',
  'swarm_mode_exit',
  'swarm_started',
  'swarm_item',
  'swarm_completed',
  'record_saved',
  'new_context_window_requested',
  'agent_profile_bound',
  'prompt_steered',
]);

/**
 * Apply one event. Unknown kinds are recorded as notices rather than dropped,
 * so a newer daemon never breaks the transcript.
 */
