
import {
  getLiveSessionById,
  interactions as coreInteractions,
  ISessionLegacyService,
  resumeSessionById,
  type IDisposable,
  type Scope,
} from '@hilbras/omnicode-core';
import type { TranscriptInteraction, TranscriptTurn } from '@hilbras/omnicode-transcript';
import type { RawData, WebSocket } from 'ws';

import type { TranscriptService } from '../../../services/transcript/transcriptService';
import { ensureMainAgent, MAIN_AGENT_ID } from '../../mainAgent';
import { omnicodePermissionToKap, type KapPermissionMode } from '../../../routes/kapPermissionDialect';
import {
  diffTurns,
  projectTurns,
  type KapTurn,
  type KapTurnHeader,
  type SentState,
} from './conversationProjection';

const HEARTBEAT_INTERVAL_MS = 15_000;
const FEED_POLL_INTERVAL_MS = 2_000;

interface KapInboundFrame {
  type?: unknown;
  request_id?: unknown;
  session_id?: unknown;
  agent_id?: unknown;
  agent_ids?: unknown;
  task_id?: unknown;
  since_offset?: unknown;
}

const APPROVAL_EXPIRY_MS = 24 * 60 * 60 * 1000;

interface AgentProjection {
  state: SentState;
  interactions: Map<string, string>;
  feed: Map<string, string>;
}

interface SessionSubscription {
  readonly agents: Map<string, AgentProjection>;
  ops?: IDisposable;
}

export interface KapConnectionOptions {
  readonly socket: WebSocket;
  readonly core: Scope;
  readonly transcriptService: TranscriptService;
  readonly remoteAddress?: string | null;
  readonly userAgent?: string | null;
  readonly logger?: { warn?: (context: unknown, message: string) => void };
}

function rawDataToString(data: RawData): string {
  if (typeof data === 'string') return data;
  if (Buffer.isBuffer(data)) return data.toString('utf8');
  if (Array.isArray(data)) return Buffer.concat(data).toString('utf8');
  return Buffer.from(data as ArrayBuffer).toString('utf8');
}

export class KapConnectionV1 {
  readonly id: string;
  private readonly socket: WebSocket;
  private readonly core: Scope;
  private readonly transcript: TranscriptService;
  private readonly sessions = new Map<string, SessionSubscription>();
  private readonly createdAtByInteraction = new Map<string, string>();
  private readonly heartbeat: ReturnType<typeof setInterval>;
  private readonly feedPoll: ReturnType<typeof setInterval>;
  private closed = false;
  private chain: Promise<void> = Promise.resolve();

  constructor(opts: KapConnectionOptions) {
    this.socket = opts.socket;
    this.core = opts.core;
    this.transcript = opts.transcriptService;
    this.id = `kap_${Date.now().toString(36)}_${Math.random().toString(36).slice(2, 8)}`;
    this.socket.on('message', (data) => {
      this.enqueue(() => this.onMessage(data));
    });
    this.socket.on('close', () => {
      this.dispose();
    });
    this.socket.on('error', () => {
      this.dispose();
    });
    this.heartbeat = setInterval(() => {
      this.send({ type: 'ping' });
    }, HEARTBEAT_INTERVAL_MS);
    this.heartbeat.unref?.();
    this.feedPoll = setInterval(() => {
      void this.pollFeed();
    }, FEED_POLL_INTERVAL_MS);
    this.feedPoll.unref?.();
  }

  private enqueue(task: () => Promise<void>): void {
    this.chain = this.chain.then(task).catch(() => undefined);
  }

  private send(frame: unknown): void {
    if (this.closed) return;
    try {
      this.socket.send(JSON.stringify(frame));
    } catch {
      this.dispose();
    }
  }

  private respond(requestId: string, code: number, msg: string): void {
    this.send({ type: 'response', request_id: requestId, code, msg });
  }

  private async onMessage(data: RawData): Promise<void> {
    if (this.closed) return;
    let frame: KapInboundFrame;
    try {
      frame = JSON.parse(rawDataToString(data)) as KapInboundFrame;
    } catch {
      return;
    }
    if (typeof frame?.type !== 'string') return;
    switch (frame.type) {
      case 'pong':
        return;
      case 'subscribe':
        await this.onSubscribe(frame);
        return;
      case 'unsubscribe':
        this.onUnsubscribe(frame);
        return;
      case 'task.watch':
      case 'task.stop':
      case 'task.background': {
        const requestId = typeof frame.request_id === 'string' ? frame.request_id : '';
        this.respond(requestId, 40001, 'task output channels are not supported by this daemon');
        return;
      }
      default:
        return;
    }
  }

  private async onSubscribe(frame: KapInboundFrame): Promise<void> {
    const requestId = typeof frame.request_id === 'string' ? frame.request_id : '';
    const sessionId = typeof frame.session_id === 'string' ? frame.session_id : '';
    if (sessionId === '') {
      this.respond(requestId, 40000, 'session_id is required');
      return;
    }
    const requested = Array.isArray(frame.agent_ids)
      ? frame.agent_ids.filter((id): id is string => typeof id === 'string')
      : [];
    const agentIds = requested.length > 0 ? requested : [MAIN_AGENT_ID];
    try {
      if (getLiveSessionById(this.core.accessor, sessionId) === undefined) {
        const handle = await resumeSessionById(this.core.accessor, sessionId);
        if (handle === undefined) {
          this.respond(requestId, 40400, `session not found: ${sessionId}`);
          return;
        }
        await ensureMainAgent(handle);
      }
      if (this.transcript.forSessionLive(sessionId) === undefined) {
        this.respond(requestId, 50000, `session transcript unavailable: ${sessionId}`);
        return;
      }
      await this.transcript.whenReady(sessionId);
      for (const agentId of agentIds) {
        await this.transcript.ensureAgentHistory(sessionId, agentId);
      }
      this.respond(requestId, 0, 'success');
      this.ensureSessionListener(sessionId);
      const subscription = this.sessions.get(sessionId);
      if (subscription === undefined) return;
      for (const agentId of agentIds) {
        if (subscription.agents.has(agentId)) continue;
        subscription.agents.set(agentId, {
          state: new Map(),
          interactions: new Map(),
          feed: new Map(),
        });
        this.sendSnapshot(sessionId, agentId);
      }
    } catch (error) {
      this.respond(
        requestId,
        50000,
        error instanceof Error ? error.message : `subscribe failed: ${String(error)}`,
      );
    }
  }

  private onUnsubscribe(frame: KapInboundFrame): void {
    const sessionId = typeof frame.session_id === 'string' ? frame.session_id : '';
    const subscription = this.sessions.get(sessionId);
    if (subscription === undefined) return;
    const requested = Array.isArray(frame.agent_ids)
      ? frame.agent_ids.filter((id): id is string => typeof id === 'string')
      : [];
    if (requested.length === 0) {
      this.dropSession(sessionId);
      return;
    }
    for (const agentId of requested) subscription.agents.delete(agentId);
    if (subscription.agents.size === 0) this.dropSession(sessionId);
  }

  private ensureSessionListener(sessionId: string): void {
    const existing = this.sessions.get(sessionId);
    if (existing !== undefined) return;
    const subscription: SessionSubscription = { agents: new Map() };
    this.sessions.set(sessionId, subscription);
    subscription.ops = this.transcript.onSessionOps(sessionId, (event) => {
      const current = this.sessions.get(sessionId);
      if (current === undefined) return;
      if (!current.agents.has(event.agentId)) return;
      this.pushAgentFrames(sessionId, event.agentId);
    });
  }

  private projectAgent(sessionId: string, agentId: string): KapTurn[] | undefined {
    const store = this.transcript.forSessionLive(sessionId);
    const agent = store?.getAgent(agentId);
    if (agent === undefined) return undefined;
    const turns = agent
      .getItems()
      .filter((item): item is TranscriptTurn => item.kind === 'turn');
    return projectTurns({
      turns,
      attachments: agent.getAttachments(),
      now: () => new Date().toISOString(),
    });
  }

  private sendSnapshot(sessionId: string, agentId: string): void {
    const turns = this.projectAgent(sessionId, agentId);
    if (turns === undefined) return;
    this.send({
      type: 'turns',
      session_id: sessionId,
      agent_id: agentId,
      turns,
      has_more: false,
    });
    const subscription = this.sessions.get(sessionId);
    const agent = subscription?.agents.get(agentId);
    if (agent === undefined) return;
    agent.state = new Map(
      turns.map((turn) => [
        turn.turn_id,
        { header: headerOf(turn), items: new Map(turn.items.map((item) => [item.item_id, item])) },
      ]),
    );
    agent.interactions = new Map();
    for (const interaction of this.storeInteractions(sessionId, agentId) ?? []) {
      if (interaction.state !== 'pending') continue;
      const frame = this.interactionFrame(sessionId, agentId, interaction);
      agent.interactions.set(interaction.interactionId, JSON.stringify(frame));
      this.send(frame);
    }
    void this.pushFeedFrames(sessionId, agentId, true);
  }

  private pushAgentFrames(sessionId: string, agentId: string): void {
    const subscription = this.sessions.get(sessionId);
    const projection = subscription?.agents.get(agentId);
    if (projection === undefined) return;
    const turns = this.projectAgent(sessionId, agentId);
    if (turns === undefined) return;
    const frames = diffTurns(projection.state, turns);
    for (const frame of frames) {
      this.send({ ...frame, session_id: sessionId, agent_id: agentId });
    }
    for (const interaction of this.storeInteractions(sessionId, agentId) ?? []) {
      const frame = this.interactionFrame(sessionId, agentId, interaction);
      const serialized = JSON.stringify(frame);
      if (projection.interactions.get(interaction.interactionId) === serialized) continue;
      projection.interactions.set(interaction.interactionId, serialized);
      this.send(frame);
    }
    void this.pushFeedFrames(sessionId, agentId);
  }

  private async pollFeed(): Promise<void> {
    for (const [sessionId, subscription] of this.sessions) {
      for (const agentId of subscription.agents.keys()) {
        await this.pushFeedFrames(sessionId, agentId);
      }
    }
  }

  private async pushFeedFrames(
    sessionId: string,
    agentId: string,
    initial = false,
  ): Promise<void> {
    if (agentId !== MAIN_AGENT_ID) return;
    const subscription = this.sessions.get(sessionId);
    const projection = subscription?.agents.get(agentId);
    if (projection === undefined) return;
    const status = await this.sessionStatus(sessionId);
    if (status === undefined) return;
    const now = new Date().toISOString();
    const agentFrame: Record<string, unknown> = {
      type: 'agent',
      session_id: sessionId,
      agent_id: agentId,
      event_created_at: now,
      status: status.busy ? 'running' : 'idle',
      compacting: false,
      plan_mode: status.plan_mode,
      swarm_mode: status.swarm_mode,
      tower_mode: status.tower_mode === true,
      permission_mode: omnicodePermissionToKap(status.permission as KapPermissionMode),
      ...(status.model === undefined || status.model === ''
        ? {}
        : { model: status.model }),
      ...(status.thinking_level === '' ? {} : { thinking: status.thinking_level }),
    };
    const contextFrame: Record<string, unknown> = {
      type: 'context',
      session_id: sessionId,
      agent_id: agentId,
      event_created_at: now,
      context_tokens: status.context_tokens,
      ...(status.max_context_tokens === undefined
        ? {}
        : { max_context_tokens: status.max_context_tokens }),
    };
    const goalMeta = this.transcriptGoal(sessionId);
    const goalFrame: Record<string, unknown> = {
      type: 'goal',
      session_id: sessionId,
      agent_id: agentId,
      event_created_at: now,
      ...(goalMeta === undefined ? {} : { goal: goalMeta }),
    };
    const todoFrame: Record<string, unknown> = {
      type: 'todo',
      session_id: sessionId,
      agent_id: agentId,
      event_created_at: now,
      items: this.transcriptTodos(sessionId),
    };
    const taskListFrame: Record<string, unknown> = {
      type: 'task.list',
      session_id: sessionId,
      agent_id: agentId,
      tasks: [],
    };
    const payload: Array<[string, Record<string, unknown>]> = [
      ['task.list', taskListFrame],
      ['agent', agentFrame],
      ['context', contextFrame],
      ['goal', goalFrame],
      ['todo', todoFrame],
    ];
    for (const [frameType, frame] of payload) {
      const stable = JSON.stringify({ ...frame, event_created_at: undefined });
      if (initial || projection.feed.get(frameType) !== stable) {
        projection.feed.set(frameType, stable);
        this.send(frame);
      }
    }
  }

  private async sessionStatus(
    sessionId: string,
  ): Promise<{
    busy: boolean;
    model?: string;
    thinking_level: string;
    permission: string;
    plan_mode: boolean;
    swarm_mode: boolean;
    tower_mode?: boolean;
    context_tokens: number;
    max_context_tokens?: number;
  } | undefined> {
    try {
      return await this.core.accessor.get(ISessionLegacyService).status(sessionId);
    } catch {
      return undefined;
    }
  }

  private transcriptGoal(sessionId: string): Record<string, unknown> | undefined {
    const store = this.transcript.forSessionLive(sessionId);
    const agent = store?.getAgent(MAIN_AGENT_ID);
    const goal = agent?.getMeta().goal;
    if (goal === undefined) return undefined;
    return {
      objective: goal.objective,
      status: goal.status,
      ...(goal.completionCriterion === undefined
        ? {}
        : { completion_criterion: goal.completionCriterion }),
      turns_used: 0,
      tokens_used: goal.budgetUsed ?? 0,
      wall_clock_ms: 0,
    };
  }

  private transcriptTodos(
    sessionId: string,
  ): { title: string; status: 'pending' | 'in_progress' | 'done' }[] {
    const store = this.transcript.forSessionLive(sessionId);
    const agent = store?.getAgent(MAIN_AGENT_ID);
    if (agent === undefined) return [];
    const latest = [...agent.getTodos().values()].at(-1);
    if (latest === undefined) return [];
    return latest.items.map((item) => ({ title: item.title, status: item.status }));
  }

  private storeInteractions(
    sessionId: string,
    agentId: string,
  ): readonly TranscriptInteraction[] | undefined {
    const store = this.transcript.forSessionLive(sessionId);
    const agent = store?.getAgent(agentId);
    return agent === undefined ? undefined : [...agent.getInteractions().values()];
  }

  private interactionFrame(
    sessionId: string,
    agentId: string,
    interaction: TranscriptInteraction,
  ): Record<string, unknown> {
    const ended = interaction.state !== 'pending';
    const createdAt = this.interactionCreatedAt(interaction.interactionId);
    const request =
      interaction.interactionKind === 'approval'
        ? approvalRequestOf(interaction.request, createdAt)
        : interaction.request;
    return {
      type: 'interaction',
      session_id: sessionId,
      agent_id: agentId,
      event_created_at: createdAt,
      interaction_id: interaction.interactionId,
      kind: interaction.interactionKind,
      status: ended ? 'ended' : 'pending',
      ...(ended ? { outcome: interaction.state, ended_at: createdAt } : {}),
      ...(interaction.toolCallId === undefined ? {} : { tool_call_id: interaction.toolCallId }),
      request,
      ...(interaction.response === undefined ? {} : { response: interaction.response }),
    };
  }

  private interactionCreatedAt(interactionId: string): string {
    const cached = this.createdAtByInteraction.get(interactionId);
    if (cached !== undefined) return cached;
    const interaction = coreInteractions.findOne({ id: interactionId });
    const iso =
      interaction === undefined
        ? new Date().toISOString()
        : new Date(interaction.createdAt).toISOString();
    this.createdAtByInteraction.set(interactionId, iso);
    return iso;
  }

  private dropSession(sessionId: string): void {
    const subscription = this.sessions.get(sessionId);
    if (subscription === undefined) return;
    subscription.ops?.dispose();
    this.sessions.delete(sessionId);
  }

  private dispose(): void {
    if (this.closed) return;
    this.closed = true;
    clearInterval(this.heartbeat);
    clearInterval(this.feedPoll);
    for (const sessionId of this.sessions.keys()) this.dropSession(sessionId);
    try {
      this.socket.close(1000);
    } catch {
    }
  }
}

function headerOf(turn: KapTurn): KapTurnHeader {
  const { items: _items, ...header } = turn;
  return header;
}

function approvalRequestOf(request: unknown, createdAt: string): Record<string, unknown> {
  const payload =
    request !== null && typeof request === 'object' ? (request as Record<string, unknown>) : {};
  const expiresAt = new Date(new Date(createdAt).getTime() + APPROVAL_EXPIRY_MS).toISOString();
  return {
    tool_name: typeof payload['toolName'] === 'string' ? payload['toolName'] : '',
    action: typeof payload['action'] === 'string' ? payload['action'] : '',
    ...(payload['display'] === undefined ? {} : { tool_input_display: payload['display'] }),
    expires_at: expiresAt,
  };
}
