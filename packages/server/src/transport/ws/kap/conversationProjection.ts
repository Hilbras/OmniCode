
import type {
  AttachmentId,
  TranscriptAttachment,
  TranscriptFrame,
  TranscriptStep,
  TranscriptTurn,
  ToolCallFrame,
} from '@hilbras/omnicode-transcript';

export interface KapUsage {
  input_other: number;
  output: number;
  input_cache_read: number;
  input_cache_creation: number;
}

export interface KapStep {
  index: number;
  outcome: 'completed' | 'interrupted' | 'failed';
  started_at: string;
  ended_at?: string;
  finish_reason?: string;
  usage?: KapUsage;
}

export type KapOutcome = 'completed' | 'interrupted' | 'failed';

export interface KapTurnError {
  code: string;
  message: string;
}

export interface KapTurnHeader {
  turn_id: string;
  ordinal: number;
  kind: 'agent' | 'system';
  status: 'running' | 'ended';
  outcome?: KapOutcome;
  error?: KapTurnError;
  turn_number?: number;
  started_at: string;
  ended_at?: string;
  duration_ms?: number;
  usage?: KapUsage;
  steps: KapStep[];
}

interface KapItemBase {
  item_id: string;
  step_index?: number;
  status: 'running' | 'ended';
  outcome?: KapOutcome;
  created_at: string;
}

export interface KapUserMessageItem extends KapItemBase {
  type: 'user_message';
  prompt_ids: string[];
  placement: 'opener' | 'steer';
  origin: Record<string, unknown>;
  text: string;
  attachments: Record<string, unknown>[];
  skills: { name: string; path?: string; args?: string }[];
}

export interface KapAssistantItem extends KapItemBase {
  type: 'assistant_message';
  text: string;
}

export interface KapReasoningItem extends KapItemBase {
  type: 'reasoning';
  text: string;
  started_at: string;
  duration_ms?: number;
}

export interface KapToolItem extends KapItemBase {
  type: 'tool_call';
  name: string;
  stage?: 'input' | 'awaiting_approval' | 'executing';
  input?: unknown;
  input_text?: string;
  display?: unknown;
  output?: string;
  error?: string;
  progress?: Record<string, unknown>;
  task_id?: string;
  interaction_id?: string;
  agent_refs?: { agent_id: string; role: 'child' | 'member' }[];
  started_at: string;
  ended_at?: string;
}

export interface KapNotificationItem extends KapItemBase {
  type: 'notification';
  notification_id: string;
  title: string;
  body: string;
  severity: 'info' | 'warning' | 'error';
  notification_type: string;
  source: { kind: string; id: string };
}

export type KapItem =
  | KapUserMessageItem
  | KapAssistantItem
  | KapReasoningItem
  | KapToolItem
  | KapNotificationItem;

export interface KapTurn extends KapTurnHeader {
  items: KapItem[];
}

export type KapFrame =
  | { type: 'turn.started'; turn: KapTurnHeader }
  | { type: 'turn.ended'; turn: KapTurnHeader }
  | { type: 'turn.updated'; turn_id: string; step: KapStep }
  | { type: 'item.started'; turn_id: string; item: KapItem }
  | { type: 'item.ended'; turn_id: string; item: KapItem }
  | { type: 'item.updated'; turn_id: string; item_id: string; set: Record<string, unknown> }
  | { type: 'item.delta'; turn_id: string; item_id: string; field: 'text' | 'input_text' | 'output'; delta: string }
  | { type: 'item.removed'; turn_id: string; item_id: string }
  | { type: 'turns.removed'; turn_ids: string[] };

export interface ProjectionInput {
  readonly turns: readonly TranscriptTurn[];
  readonly attachments?: ReadonlyMap<string, TranscriptAttachment>;
  readonly now: () => string;
}


function originOf(turn: TranscriptTurn): Record<string, unknown> {
  const origin = turn.origin;
  switch (origin.kind) {
    case 'user':
      return { kind: 'user' };
    case 'cron':
      return {
        kind: 'cron',
        job_id: typeof origin.taskId === 'string' ? origin.taskId : '',
        schedule: '',
        recurring: false,
        coalesced_count: 0,
        stale: false,
      };
    case 'hook':
      return { kind: 'hook', hook_event: '' };
    case 'task':
    case 'compaction':
    case 'side':
    case 'other':
    default:
      return { kind: 'system' };
  }
}

function outcomeOfState(state: TranscriptStep['state']): KapOutcome {
  if (state === 'completed') return 'completed';
  if (state === 'interrupted') return 'interrupted';
  return 'failed';
}

function usageOfStep(step: TranscriptStep): KapUsage | undefined {
  const usage = step.usage;
  if (usage === undefined) return undefined;
  return {
    input_other: usage.inputOther,
    output: usage.output,
    input_cache_read: usage.inputCacheRead,
    input_cache_creation: usage.inputCacheCreation,
  };
}

function headerOf(turn: TranscriptTurn, steps: KapStep[], now: () => string): KapTurnHeader {
  const running = turn.state === 'queued' || turn.state === 'running';
  const usage = turn.usage;
  return {
    turn_id: turn.turnId,
    ordinal: turn.ordinal,
    kind: turn.origin.kind === 'compaction' ? 'system' : 'agent',
    status: running ? 'running' : 'ended',
    ...(running
      ? {}
      : {
          outcome:
            turn.state === 'completed'
              ? ('completed' as const)
              : turn.state === 'cancelled'
                ? ('interrupted' as const)
                : ('failed' as const),
        }),
    ...(turn.error === undefined
      ? {}
      : { error: { code: 'turn_error', message: turn.error } }),
    started_at: turn.startedAt ?? turn.endedAt ?? now(),
    ...(turn.endedAt === undefined ? {} : { ended_at: turn.endedAt }),
    ...(turn.durationMs === undefined ? {} : { duration_ms: turn.durationMs }),
    ...(usage === undefined
      ? {}
      : {
          usage: {
            input_other: usage.inputTokens ?? 0,
            output: usage.outputTokens ?? 0,
            input_cache_read: usage.cachedTokens ?? 0,
            input_cache_creation: 0,
          },
        }),
    steps,
  };
}

function toolOutputText(frame: ToolCallFrame): string | undefined {
  if (frame.output === undefined || frame.output === null) return undefined;
  if (typeof frame.output === 'string') return frame.output;
  try {
    return JSON.stringify(frame.output);
  } catch {
    return JSON.stringify({ unsupported: typeof frame.output });
  }
}

function toolProgress(frame: ToolCallFrame): Record<string, unknown> | undefined {
  const progress = frame.progress;
  if (progress === undefined) return undefined;
  return {
    ...(progress.percent === undefined ? {} : { percent: progress.percent }),
    ...(progress.text === undefined ? {} : { status: progress.text }),
    ...(progress.customKind === undefined ? {} : { custom_kind: progress.customKind }),
    ...(progress.customData === undefined ? {} : { custom_data: progress.customData }),
  };
}

function attachmentsOf(
  ids: readonly AttachmentId[] | undefined,
  ctx: ProjectionInput,
): Record<string, unknown>[] {
  return (ids ?? []).flatMap((id, index) => {
    const attachment = ctx.attachments?.get(id);
    if (attachment === undefined) return [];
    const mediaType = attachment.mediaType;
    const kind = mediaType.startsWith('image/')
      ? 'image'
      : mediaType.startsWith('video/')
        ? 'video'
        : mediaType.startsWith('audio/')
          ? 'audio'
          : 'file';
    return [
      {
        kind,
        file_id: attachment.attachmentId,
        name: attachment.name,
        media_type: mediaType,
        ...(attachment.size === undefined ? {} : { size: attachment.size }),
        ordinal: index,
      },
    ];
  });
}

function openerOf(turn: TranscriptTurn, ctx: ProjectionInput): KapUserMessageItem | null {
  const text = turn.prompt;
  if (text === undefined || text.length === 0) return null;
  return {
    item_id: `${turn.turnId}.opener`,
    status: 'ended',
    outcome: 'completed',
    created_at: turn.startedAt ?? turn.endedAt ?? ctx.now(),
    type: 'user_message',
    prompt_ids: turn.triggerPromptId === undefined ? [] : [turn.triggerPromptId],
    placement: 'opener',
    origin: originOf(turn),
    text,
    attachments: attachmentsOf(turn.attachmentIds, ctx),
    skills: [],
  };
}

function itemFromFrame(
  frame: TranscriptFrame,
  step: TranscriptStep,
  turn: TranscriptTurn,
  ctx: ProjectionInput,
  firstUserFrame: boolean,
): KapItem | null {
  const createdAt = step.startedAt ?? turn.startedAt ?? ctx.now();
  const stepRunning = step.state === 'running';
  const base: KapItemBase = {
    item_id: frame.frameId,
    step_index: step.ordinal,
    status: stepRunning ? 'running' : 'ended',
    created_at: createdAt,
    ...(stepRunning ? {} : { outcome: outcomeOfState(step.state) }),
  };
  switch (frame.kind) {
    case 'text': {
      if (frame.role === 'user') {
        const attachments = attachmentsOf(frame.attachmentIds, ctx);
        const frameOrigin = frame.origin;
        const activations =
          frameOrigin === undefined
            ? []
            : frameOrigin.kind === 'user'
              ? (frameOrigin.skillActivations ?? [])
              : [frameOrigin];
        const skills = activations.map((skill) => ({
          name: skill.skillName,
          ...(skill.skillArgs === undefined ? {} : { args: skill.skillArgs }),
        }));
        return {
          ...base,
          type: 'user_message',
          prompt_ids: [...(frame.promptIds ?? [])],
          placement: firstUserFrame ? 'opener' : 'steer',
          origin: originOf(turn),
          text: frame.text,
          attachments,
          skills,
        };
      }
      return { ...base, type: 'assistant_message', text: frame.text };
    }
    case 'thinking':
      return {
        ...base,
        type: 'reasoning',
        text: frame.text,
        started_at: createdAt,
        ...(step.endedAt === undefined ? {} : { duration_ms: undefined }),
      };
    case 'tool': {
      const running = frame.state === 'running';
      return {
        ...base,
        status: running ? 'running' : 'ended',
        ...(running
          ? {}
          : {
              outcome:
                frame.state === 'error' ? ('failed' as const) : ('completed' as const),
            }),
        type: 'tool_call',
        name: frame.name,
        ...(frame.input === undefined ? {} : { input: frame.input }),
        ...(frame.inputText === undefined ? {} : { input_text: frame.inputText }),
        ...(frame.display === undefined ? {} : { display: frame.display }),
        ...(toolOutputText(frame) === undefined ? {} : { output: toolOutputText(frame) }),
        ...(frame.error === undefined ? {} : { error: frame.error }),
        ...(toolProgress(frame) === undefined ? {} : { progress: toolProgress(frame) }),
        ...(frame.taskId === undefined ? {} : { task_id: frame.taskId }),
        ...(frame.approvalId === undefined ? {} : { interaction_id: frame.approvalId }),
        ...(frame.agentRefs === undefined
          ? {}
          : {
              agent_refs: frame.agentRefs.map((ref) => ({
                agent_id: ref.agentId,
                role: ref.role ?? 'child',
              })),
            }),
        started_at: step.startedAt ?? createdAt,
      };
    }
    case 'notice':
      return {
        ...base,
        type: 'notification',
        notification_id: frame.frameId,
        title: frame.source ?? frame.level,
        body: frame.message,
        severity: frame.level,
        notification_type: frame.source ?? 'notice',
        source: { kind: 'transcript', id: frame.frameId },
      };
    default:
      return null;
  }
}

export function projectTurns(input: ProjectionInput): KapTurn[] {
  const turns: KapTurn[] = [];
  for (const turn of input.turns) {
    const steps: KapStep[] = turn.steps.map((step) => ({
      index: step.ordinal,
      outcome: step.state === 'running' ? 'completed' : outcomeOfState(step.state),
      started_at: step.startedAt ?? turn.startedAt ?? input.now(),
      ...(step.endedAt === undefined ? {} : { ended_at: step.endedAt }),
      ...(step.finishReason === undefined ? {} : { finish_reason: step.finishReason }),
      ...(usageOfStep(step) === undefined ? {} : { usage: usageOfStep(step) }),
    }));
    const items: KapItem[] = [];
    const opener = openerOf(turn, input);
    if (opener !== null) items.push(opener);
    let firstUserFrame = opener === null;
    for (const step of turn.steps) {
      for (const frame of step.frames) {
        const item = itemFromFrame(frame, step, turn, input, firstUserFrame);
        if (item === null) continue;
        if (item.type === 'user_message') firstUserFrame = false;
        items.push(item);
      }
    }
    turns.push({ ...headerOf(turn, steps, input.now), items });
  }
  return turns;
}

export interface SentTurnState {
  readonly header: KapTurnHeader;
  readonly items: ReadonlyMap<string, KapItem>;
}

export type SentState = Map<string, SentTurnState>;

const TEXT_FIELDS = ['text', 'input_text', 'output'] as const;

function changedFields(prev: KapItem, next: KapItem): Record<string, unknown> {
  const set: Record<string, unknown> = {};
  for (const key of Object.keys(next) as (keyof KapItem)[]) {
    if (key === 'item_id') continue;
    const before = JSON.stringify((prev as unknown as Record<string, unknown>)[key]);
    const after = JSON.stringify((next as unknown as Record<string, unknown>)[key]);
    if (before !== after) set[key] = (next as unknown as Record<string, unknown>)[key];
  }
  return set;
}

export function diffTurns(
  previous: SentState,
  turns: readonly KapTurn[],
): KapFrame[] {
  const frames: KapFrame[] = [];
  const nextIds = new Set(turns.map((turn) => turn.turn_id));
  const removed = [...previous.keys()].filter((id) => !nextIds.has(id));
  if (removed.length > 0) {
    frames.push({ type: 'turns.removed', turn_ids: removed });
    for (const id of removed) previous.delete(id);
  }
  for (const turn of turns) {
    const baseline = previous.get(turn.turn_id);
    if (baseline === undefined) {
      frames.push({ type: 'turn.started', turn: headerWithoutItems(turn) });
      for (const item of turn.items) {
        frames.push({ type: 'item.started', turn_id: turn.turn_id, item });
      }
      previous.set(turn.turn_id, {
        header: headerWithoutItems(turn),
        items: new Map(turn.items.map((item) => [item.item_id, item])),
      });
      continue;
    }
    const header = headerWithoutItems(turn);
    const items = new Map(turn.items.map((item) => [item.item_id, item]));
    for (const step of header.steps) {
      const before = baseline.header.steps.find((candidate) => candidate.index === step.index);
      if (JSON.stringify(before) !== JSON.stringify(step)) {
        frames.push({ type: 'turn.updated', turn_id: turn.turn_id, step });
      }
    }
    for (const item of turn.items) {
      const before = baseline.items.get(item.item_id);
      if (before === undefined) {
        frames.push({ type: 'item.started', turn_id: turn.turn_id, item });
        continue;
      }
      if (JSON.stringify(before) === JSON.stringify(item)) continue;
      const beforeRecord = before as unknown as Record<string, unknown>;
      const afterRecord = item as unknown as Record<string, unknown>;
      let deltasSent = false;
      for (const field of TEXT_FIELDS) {
        const previousText = beforeRecord[field];
        const nextText = afterRecord[field];
        if (typeof previousText !== 'string' || typeof nextText !== 'string') continue;
        if (!nextText.startsWith(previousText)) continue;
        const delta = nextText.slice(previousText.length);
        if (delta.length === 0) continue;
        frames.push({ type: 'item.delta', turn_id: turn.turn_id, item_id: item.item_id, field, delta });
        deltasSent = true;
      }
      const set = changedFields(before, item);
      delete set['text'];
      delete set['input_text'];
      delete set['output'];
      if (deltasSent) {
        for (const field of TEXT_FIELDS) {
          const previousText = beforeRecord[field];
          const nextText = afterRecord[field];
          if (
            typeof previousText === 'string' &&
            typeof nextText === 'string' &&
            nextText.startsWith(previousText)
          ) {
            delete set[field];
          }
        }
      }
      if (before.status === 'running' && item.status === 'ended') {
        frames.push({ type: 'item.ended', turn_id: turn.turn_id, item });
      } else if (Object.keys(set).length > 0) {
        frames.push({
          type: 'item.updated',
          turn_id: turn.turn_id,
          item_id: item.item_id,
          set,
        });
      }
    }
    for (const id of baseline.items.keys()) {
      if (items.has(id)) continue;
      frames.push({ type: 'item.removed', turn_id: turn.turn_id, item_id: id });
    }
    if (header.status === 'ended' && baseline.header.status === 'running') {
      frames.push({ type: 'turn.ended', turn: header });
    }
    previous.set(turn.turn_id, { header, items });
  }
  return frames;
}

function headerWithoutItems(turn: KapTurn): KapTurnHeader {
  const { items: _items, ...header } = turn;
  return header;
}
