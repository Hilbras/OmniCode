import {
  Error2,
  ErrorCodes as CoreErrorCodes,
  ISessionManager,
  ISessionTerminalService,
  isError2,
  resumeSessionById,
  type ISessionScopeHandle,
  type Scope,
} from '@hilbras/omnicode-core';
import type { TerminalFrame } from '@hilbras/omnicode-engine/os/interface/terminal';
import {
  detachGrades,
  transcriptSubscribeV2PayloadSchema,
  type TranscriptGradeSpec,
} from '@hilbras/omnicode-transcript';
import { ulid } from 'ulid';
import type { RawData, WebSocket } from 'ws';

import {
  terminalAttachPayloadSchema,
  terminalClosePayloadSchema,
  terminalDetachPayloadSchema,
  terminalInputPayloadSchema,
  terminalResizePayloadSchema,
  unsubscribeV2PayloadSchema,
  WS_PROTOCOL_VERSION,
  type SessionCursor,
} from '../../../protocol/ws-control';
import { ErrorCode } from '../../../protocol/error-codes';
import type { CredentialValidator } from '../../../services/auth/credentials';
import type { IConnectionRegistry } from '../connectionRegistry';
import { buildAck, buildPing, buildResyncRequired, buildServerHello } from './protocol';
import {
  type AgentFilter,
  type BroadcastDelivery,
  type BroadcastTarget,
  type ResyncReason,
  type SessionEventBroadcaster,
  type TargetSubscription,
} from './sessionEventBroadcaster';
import { type EventEnvelope, type JournalLogger } from './sessionEventJournal';

const DEFAULT_MAX_BUFFER_SIZE = 1000;

const DEFAULT_HEARTBEAT_INTERVAL_MS = 10_000;
const HEARTBEAT_MISS_LIMIT = 2;

type SessionSubscription = TargetSubscription;

const DEFAULT_FLUSH_INTERVAL_MS = 16;
const DEFAULT_MAX_BATCH_SIZE = 64;
const DEFAULT_HIGH_WATER_MARK_BYTES = 1 << 20;
const DEFAULT_BACKPRESSURE_RETRY_MS = 5;
const DEFAULT_BACKPRESSURE_MAX_DELAY_MS = 100;

interface InboundFrame {
  type: string;
  id?: string;
  payload?: Record<string, unknown>;
}

export interface WsConnectionV1Options {
  readonly socket: WebSocket;
  readonly core: Scope;
  readonly broadcaster: SessionEventBroadcaster;
  readonly connectionRegistry: IConnectionRegistry;
  readonly validateCredential?: CredentialValidator;
  readonly remoteAddress: string | null;
  readonly userAgent: string | null;
  readonly logger?: JournalLogger;
  readonly maxBufferSize?: number;
  readonly flushIntervalMs?: number;
  readonly maxBatchSize?: number;
  readonly highWaterMarkBytes?: number;
  readonly heartbeatIntervalMs?: number;
  readonly terminalsEnabled?: boolean;
  readonly terminalPolicy?: 'loopback' | 'any';
}

export class WsConnectionV1 implements BroadcastTarget {
  readonly id: string;
  readonly connectedAt: string;
  readonly remoteAddress: string | null;
  readonly userAgent: string | null;

  private readonly socket: WebSocket;
  private readonly core: Scope;
  private readonly broadcaster: SessionEventBroadcaster;
  private readonly validateCredential?: CredentialValidator;
  private readonly maxBufferSize: number;
  private readonly flushIntervalMs: number;
  private readonly maxBatchSize: number;
  private readonly highWaterMarkBytes: number;
  private readonly heartbeatIntervalMs: number;
  private readonly terminalsEnabled: boolean;
  private readonly terminalPolicy: 'loopback' | 'any';
  private readonly logger?: JournalLogger;

  private closed = false;
  private gotClientHello = false;
  readonly subscriptions = new Map<string, SessionSubscription>();
  private readonly attachedTerminals = new Map<string, Set<string>>();
  private readonly terminalServices = new Map<
    string,
    { handle: ISessionScopeHandle; service: ISessionTerminalService }
  >();
  private terminalServiceResolutionCount = 0;
  private terminalServiceCacheHits = 0;
  private controlQueue: Promise<void> = Promise.resolve();

  private outbound: unknown[] = [];
  private flushTimer?: ReturnType<typeof setTimeout>;
  private backpressureRetryTimer?: ReturnType<typeof setTimeout>;
  private backpressureSince?: number;

  private heartbeatTimer?: ReturnType<typeof setInterval>;
  private lastInboundAt = Date.now();

  constructor(opts: WsConnectionV1Options) {
    this.id = `conn_${ulid()}`;
    this.connectedAt = new Date().toISOString();
    this.remoteAddress = opts.remoteAddress;
    this.userAgent = opts.userAgent;
    this.socket = opts.socket;
    this.core = opts.core;
    this.broadcaster = opts.broadcaster;
    this.validateCredential = opts.validateCredential;
    this.logger = opts.logger;
    this.maxBufferSize = opts.maxBufferSize ?? DEFAULT_MAX_BUFFER_SIZE;
    this.flushIntervalMs = opts.flushIntervalMs ?? DEFAULT_FLUSH_INTERVAL_MS;
    this.maxBatchSize = opts.maxBatchSize ?? DEFAULT_MAX_BATCH_SIZE;
    this.highWaterMarkBytes = opts.highWaterMarkBytes ?? DEFAULT_HIGH_WATER_MARK_BYTES;
    this.heartbeatIntervalMs = opts.heartbeatIntervalMs ?? DEFAULT_HEARTBEAT_INTERVAL_MS;
    this.terminalsEnabled = opts.terminalsEnabled ?? true;
    this.terminalPolicy = opts.terminalPolicy ?? 'loopback';

    this.socket.on('message', (data: RawData) => this.onMessage(data));
    this.socket.on('close', () => this.onClose());
    this.socket.on('error', () => this.onClose());

    opts.connectionRegistry.add(this);
    this.broadcaster.addGlobalTarget(this);
    this.sendImmediateFrame(
      buildServerHello({
        ws_connection_id: this.id,
        protocol_version: WS_PROTOCOL_VERSION,
        heartbeat_ms: this.heartbeatIntervalMs,
        max_event_buffer_size: this.maxBufferSize,
        capabilities: { event_batching: false, compression: false },
      }),
    );
    this.heartbeatTimer = setInterval(() => {
      this.onHeartbeat();
    }, this.heartbeatIntervalMs);
    this.heartbeatTimer.unref?.();
  }

  get hasClientHello(): boolean {
    return this.gotClientHello;
  }

  get subscriptionSessionIds(): readonly string[] {
    return Array.from(this.subscriptions.keys()).toSorted();
  }

  get terminalServiceResolutions(): number {
    return this.terminalServiceResolutionCount;
  }

  get terminalServiceCacheHitCount(): number {
    return this.terminalServiceCacheHits;
  }

  get cachedTerminalSessionCount(): number {
    return this.terminalServices.size;
  }

  get attachedTerminalCount(): number {
    let count = 0;
    for (const terminals of this.attachedTerminals.values()) count += terminals.size;
    return count;
  }

  send(envelope: EventEnvelope, delivery: BroadcastDelivery = 'subscription'): void {
    if (delivery === 'immediate') this.sendImmediateFrame(envelope);
    else this.sendSubscribedFrame(envelope);
  }

  private onMessage(data: RawData): void {
    if (this.closed) return;
    let frame: InboundFrame;
    try {
      frame = JSON.parse(rawDataToString(data)) as InboundFrame;
    } catch {
      return;
    }
    if (typeof frame?.type !== 'string') return;
    this.lastInboundAt = Date.now();

    switch (frame.type) {
      case 'pong':
        return;
      case 'client_hello':
        this.enqueueControl(() => this.onClientHello(frame));
        return;
      case 'subscribe':
        this.enqueueControl(() => this.onSubscribe(frame));
        return;
      case 'subscribe_v2':
        this.enqueueControl(() => this.onSubscribeV2(frame));
        return;
      case 'unsubscribe_v2':
        this.enqueueControl(() => this.onUnsubscribeV2(frame));
        return;
      case 'unsubscribe':
        this.enqueueControl(() => this.onUnsubscribe(frame));
        return;
      case 'terminal_attach':
        this.enqueueControl(() => this.onTerminalAttach(frame));
        return;
      case 'terminal_detach':
        this.enqueueControl(() => this.onTerminalDetach(frame));
        return;
      case 'terminal_input':
        this.enqueueControl(() => this.onTerminalInput(frame));
        return;
      case 'terminal_resize':
        this.enqueueControl(() => this.onTerminalResize(frame));
        return;
      case 'terminal_close':
        this.enqueueControl(() => this.onTerminalClose(frame));
        return;
      default:
        return;
    }
  }

  private enqueueControl(task: () => Promise<void>): void {
    this.controlQueue = this.controlQueue.then(task).catch(() => {});
  }

  private onHeartbeat(): void {
    if (Date.now() - this.lastInboundAt >= this.heartbeatIntervalMs * HEARTBEAT_MISS_LIMIT) {
      this.close(1001, 'heartbeat timeout');
      return;
    }
    this.sendImmediateFrame(buildPing(ulid()));
  }

  private async onClientHello(frame: InboundFrame): Promise<void> {
    if (!(await this.authorize(frame))) return;
    this.gotClientHello = true;

    const payload = frame.payload ?? {};
    const subscriptions = asStringArray(payload['subscriptions']);
    const cursors = payload['cursors'] as Record<string, SessionCursor> | undefined;
    const agentFilter = parseAgentFilter(payload['agent_filter']);

    if (payload['client_id'] === 'omnicode-inspect') this.broadcaster.addDiEventTarget(this);

    const accepted: string[] = [];
    const resyncRequired: string[] = [];
    const serverCursors: Record<string, { seq: number; epoch?: string }> = {};

    for (const sid of subscriptions) {
      await this.attachSession(
        sid,
        cursors?.[sid],
        agentFilter?.[sid],
        this.subscriptions.get(sid)?.transcriptGrades,
        undefined,
        { accepted, resyncRequired, serverCursors },
      );
    }

    this.sendImmediateFrame(
      buildAck(frame.id ?? '', 0, 'success', {
        accepted_subscriptions: accepted,
        resync_required: resyncRequired,
        cursors: serverCursors,
      }),
    );
  }

  private async onSubscribe(frame: InboundFrame): Promise<void> {
    const payload = frame.payload ?? {};
    const sessionIds = asStringArray(payload['session_ids']);
    const cursors = payload['cursors'] as Record<string, SessionCursor> | undefined;
    const agentFilter = parseAgentFilter(payload['agent_filter']);

    const accepted: string[] = [];
    const notFound: string[] = [];
    const resyncRequired: string[] = [];
    const serverCursors: Record<string, { seq: number; epoch?: string }> = {};

    for (const sid of sessionIds) {
      await this.attachSession(
        sid,
        cursors?.[sid],
        agentFilter?.[sid],
        this.subscriptions.get(sid)?.transcriptGrades,
        undefined,
        { accepted, resyncRequired, serverCursors, notFound },
      );
    }

    this.sendImmediateFrame(
      buildAck(frame.id ?? '', 0, 'success', {
        accepted,
        not_found: notFound,
        resync_required: resyncRequired,
        cursors: serverCursors,
      }),
    );
  }

  private async onSubscribeV2(frame: InboundFrame): Promise<void> {
    const parsed = transcriptSubscribeV2PayloadSchema.safeParse(frame.payload ?? {});
    if (!parsed.success) {
      this.sendImmediateFrame(buildAck(frame.id ?? '', 1, 'invalid subscribe_v2 payload', {}));
      return;
    }
    const sid = parsed.data.session_id;

    const accepted: string[] = [];
    const notFound: string[] = [];
    const resyncRequired: string[] = [];
    const serverCursors: Record<string, { seq: number; epoch?: string }> = {};

    await this.attachSession(
      sid,
      undefined,
      this.subscriptions.get(sid)?.agentFilter,
      parsed.data.transcript,
      parsed.data.transcript_since,
      { accepted, resyncRequired, serverCursors, notFound },
    );

    this.sendImmediateFrame(
      buildAck(frame.id ?? '', 0, 'success', {
        accepted,
        not_found: notFound,
        resync_required: resyncRequired,
        cursors: serverCursors,
      }),
    );
  }

  private async onUnsubscribeV2(frame: InboundFrame): Promise<void> {
    const parsed = unsubscribeV2PayloadSchema.safeParse(frame.payload ?? {});
    if (!parsed.success) {
      this.sendImmediateFrame(buildAck(frame.id ?? '', 1, 'invalid unsubscribe_v2 payload', {}));
      return;
    }
    const sid = parsed.data.session_id;
    const agentIds = parsed.data.agent_ids;

    const existing = this.subscriptions.get(sid);
    if (existing !== undefined) {
      this.broadcaster.unsubscribeTranscript(sid, this, agentIds);
      this.subscriptions.set(sid, {
        agentFilter: existing.agentFilter,
        transcriptGrades:
          agentIds === undefined ? undefined : detachGrades(existing.transcriptGrades, agentIds),
      });
    }

    this.sendImmediateFrame(
      buildAck(frame.id ?? '', 0, 'success', {
        accepted: [sid],
        not_found: [],
        resync_required: [],
      }),
    );
  }

  private async onUnsubscribe(frame: InboundFrame): Promise<void> {
    const payload = frame.payload ?? {};
    const sessionIds = asStringArray(payload['session_ids']);
    for (const sid of sessionIds) {
      this.broadcaster.unsubscribe(sid, this);
      this.subscriptions.delete(sid);
    }
    this.sendImmediateFrame(
      buildAck(frame.id ?? '', 0, 'success', {
        accepted: [],
        not_found: [],
        resync_required: [],
      }),
    );
  }

  private terminalControlAllowed(): boolean {
    if (!this.terminalsEnabled) return false;
    if (this.terminalPolicy === 'any') return true;
    return isLoopbackAddress(this.remoteAddress);
  }

  private rejectTerminalControl(id: string): boolean {
    if (this.terminalControlAllowed()) return false;
    this.sendImmediateFrame(
      buildAck(
        id,
        ErrorCode.TERMINAL_REMOTE_FORBIDDEN,
        'terminal control is not available for this connection',
        {},
      ),
    );
    return true;
  }

  private async resolveTerminalService(sessionId: string): Promise<ISessionTerminalService> {
    const sessions = this.core.accessor.get(ISessionManager);
    const cached = this.terminalServices.get(sessionId);
    if (cached !== undefined && sessions.get(sessionId) === cached.handle) {
      this.terminalServiceCacheHits += 1;
      return cached.service;
    }
    const session = await resumeSessionById(this.core.accessor, sessionId);
    if (session === undefined) {
      this.terminalServices.delete(sessionId);
      throw new Error2(CoreErrorCodes.SESSION_NOT_FOUND, `session ${sessionId} does not exist`);
    }
    const service = session.accessor.get(ISessionTerminalService);
    this.terminalServices.set(sessionId, { handle: session, service });
    this.terminalServiceResolutionCount += 1;
    return service;
  }

  private terminalFailure(id: string, error: unknown): void {
    let code: ErrorCode = ErrorCode.VALIDATION_FAILED;
    if (isError2(error)) {
      if (error.code === CoreErrorCodes.TERMINAL_NOT_FOUND) code = ErrorCode.TERMINAL_NOT_FOUND;
      else if (error.code === CoreErrorCodes.SESSION_NOT_FOUND) code = ErrorCode.SESSION_NOT_FOUND;
    }
    const msg = error instanceof Error ? error.message : 'terminal operation failed';
    this.sendImmediateFrame(buildAck(id, code, msg, {}));
  }

  private pushTerminalFrame(frame: TerminalFrame): void {
    const envelope: EventEnvelope = {
      type: frame.type,
      seq: frame.seq,
      session_id: frame.session_id,
      terminal_id: frame.terminal_id,
      timestamp: frame.timestamp,
      payload: frame.payload,
    };
    this.sendImmediateFrame(envelope);
  }

  private async onTerminalAttach(frame: InboundFrame): Promise<void> {
    const id = frame.id ?? '';
    if (this.rejectTerminalControl(id)) return;
    const parsed = terminalAttachPayloadSchema.safeParse(frame.payload ?? {});
    if (!parsed.success) {
      this.sendImmediateFrame(buildAck(id, ErrorCode.VALIDATION_FAILED, 'invalid payload', {}));
      return;
    }
    const { session_id: sid, terminal_id: tid, since_seq } = parsed.data;
    try {
      const service = await this.resolveTerminalService(sid);
      const { replayed, oldest_seq, current_seq, gap } = await service.attach(
        tid,
        { id: this.id, send: (terminalFrame) => this.pushTerminalFrame(terminalFrame) },
        { sinceSeq: since_seq },
      );
      if (this.closed) {
        service.detach(tid, this.id);
        return;
      }
      let attached = this.attachedTerminals.get(sid);
      if (attached === undefined) {
        attached = new Set();
        this.attachedTerminals.set(sid, attached);
      }
      attached.add(tid);
      this.sendImmediateFrame(
        buildAck(id, 0, 'success', {
          attached: true,
          replayed,
          oldest_seq,
          current_seq,
          ...(gap === undefined ? {} : { gap }),
        }),
      );
    } catch (error) {
      this.terminalFailure(id, error);
    }
  }

  private async onTerminalDetach(frame: InboundFrame): Promise<void> {
    const id = frame.id ?? '';
    if (this.rejectTerminalControl(id)) return;
    const parsed = terminalDetachPayloadSchema.safeParse(frame.payload ?? {});
    if (!parsed.success) {
      this.sendImmediateFrame(buildAck(id, ErrorCode.VALIDATION_FAILED, 'invalid payload', {}));
      return;
    }
    const { session_id: sid, terminal_id: tid } = parsed.data;
    try {
      const service = await this.resolveTerminalService(sid);
      service.detach(tid, this.id);
      this.attachedTerminals.get(sid)?.delete(tid);
      this.sendImmediateFrame(buildAck(id, 0, 'success', { detached: true }));
    } catch (error) {
      this.terminalFailure(id, error);
    }
  }

  private async onTerminalInput(frame: InboundFrame): Promise<void> {
    const id = frame.id ?? '';
    if (this.rejectTerminalControl(id)) return;
    const parsed = terminalInputPayloadSchema.safeParse(frame.payload ?? {});
    if (!parsed.success) {
      this.sendImmediateFrame(buildAck(id, ErrorCode.VALIDATION_FAILED, 'invalid payload', {}));
      return;
    }
    const { session_id: sid, terminal_id: tid, data } = parsed.data;
    try {
      const service = await this.resolveTerminalService(sid);
      await service.write(tid, data);
      this.sendImmediateFrame(buildAck(id, 0, 'success', { accepted: true }));
    } catch (error) {
      this.terminalFailure(id, error);
    }
  }

  private async onTerminalResize(frame: InboundFrame): Promise<void> {
    const id = frame.id ?? '';
    if (this.rejectTerminalControl(id)) return;
    const parsed = terminalResizePayloadSchema.safeParse(frame.payload ?? {});
    if (!parsed.success) {
      this.sendImmediateFrame(buildAck(id, ErrorCode.VALIDATION_FAILED, 'invalid payload', {}));
      return;
    }
    const { session_id: sid, terminal_id: tid, cols, rows } = parsed.data;
    try {
      const service = await this.resolveTerminalService(sid);
      await service.resize(tid, cols, rows);
      this.sendImmediateFrame(buildAck(id, 0, 'success', { resized: true }));
    } catch (error) {
      this.terminalFailure(id, error);
    }
  }

  private async onTerminalClose(frame: InboundFrame): Promise<void> {
    const id = frame.id ?? '';
    if (this.rejectTerminalControl(id)) return;
    const parsed = terminalClosePayloadSchema.safeParse(frame.payload ?? {});
    if (!parsed.success) {
      this.sendImmediateFrame(buildAck(id, ErrorCode.VALIDATION_FAILED, 'invalid payload', {}));
      return;
    }
    const { session_id: sid, terminal_id: tid } = parsed.data;
    try {
      const service = await this.resolveTerminalService(sid);
      await service.close(tid);
      this.attachedTerminals.get(sid)?.delete(tid);
      this.sendImmediateFrame(buildAck(id, 0, 'success', { closed: true }));
    } catch (error) {
      this.terminalFailure(id, error);
    }
  }

  private async attachSession(
    sid: string,
    cursor: SessionCursor | undefined,
    filter: AgentFilter | undefined,
    transcriptGrades: TranscriptGradeSpec | undefined,
    transcriptSince: Record<string, number> | undefined,
    collectors: {
      accepted: string[];
      resyncRequired: string[];
      serverCursors: Record<string, { seq: number; epoch?: string }>;
      notFound?: string[];
    },
  ): Promise<void> {
    const { accepted, resyncRequired, serverCursors, notFound } = collectors;
    const ok = await this.broadcaster.subscribe(sid, this, filter, transcriptGrades, {
      deferTranscriptReset: cursor !== undefined,
      transcriptSince,
    });
    if (!ok) {
      if (notFound !== undefined) notFound.push(sid);
      else resyncRequired.push(sid);
      return;
    }
    this.subscriptions.set(sid, { agentFilter: filter, transcriptGrades });
    accepted.push(sid);
    if (cursor !== undefined) {
      await this.replay(sid, cursor, filter, transcriptGrades, resyncRequired, serverCursors);
      await this.broadcaster.flushTranscriptSeed(sid, this);
    } else {
      const cur = await this.broadcaster.getCursor(sid);
      serverCursors[sid] = cur;
    }
  }

  private async replay(
    sid: string,
    cursor: SessionCursor,
    filter: AgentFilter | undefined,
    transcriptGrades: TranscriptGradeSpec | undefined,
    resyncRequired: string[],
    serverCursors: Record<string, { seq: number; epoch?: string }>,
  ): Promise<void> {
    const result = await this.broadcaster.getBufferedSince(sid, cursor, filter, transcriptGrades);
    if (result.resyncRequired !== false) {
      this.sendImmediateFrame(
        buildResyncRequired(
          sid,
          result.resyncRequired as ResyncReason,
          result.currentSeq,
          result.epoch,
        ),
      );
      resyncRequired.push(sid);
    } else {
      for (const { envelope } of result.events) this.sendSubscribedFrame(envelope);
    }
    serverCursors[sid] = { seq: result.currentSeq, epoch: result.epoch };
  }

  private async authorize(frame: InboundFrame): Promise<boolean> {
    const payload = frame.payload ?? {};
    const token = typeof payload['token'] === 'string' ? (payload['token'] as string) : undefined;
    if (token === undefined || this.validateCredential === undefined) return true;
    let ok = false;
    try {
      ok = await this.validateCredential(token);
    } catch {
      ok = false;
    }
    if (!ok) {
      this.sendImmediateFrame(buildAck(frame.id ?? '', 40112, 'unauthorized', {}));
      this.close();
      return false;
    }
    return true;
  }

  private sendSubscribedFrame(msg: unknown): void {
    if (this.closed) return;
    this.outbound.push(msg);
    if (this.outbound.length >= this.maxBatchSize) {
      this.flush();
      return;
    }
    this.scheduleFlush();
  }

  private sendImmediateFrame(msg: unknown): void {
    if (this.closed) return;
    this.outbound.push(msg);
    this.flush();
  }

  private scheduleFlush(): void {
    if (this.flushTimer !== undefined) return;
    this.flushTimer = setTimeout(() => {
      this.flushTimer = undefined;
      this.flush();
    }, this.flushIntervalMs);
    this.flushTimer.unref?.();
  }

  private flush(force = false): void {
    if (this.flushTimer !== undefined) {
      clearTimeout(this.flushTimer);
      this.flushTimer = undefined;
    }
    if (this.outbound.length === 0) return;
    if (this.closed || this.socket.readyState !== this.socket.OPEN) {
      this.outbound = [];
      return;
    }

    if (!force && this.socket.bufferedAmount > this.highWaterMarkBytes) {
      this.deferForBackpressure();
      return;
    }
    this.backpressureSince = undefined;

    const frames = coalesceFrames(this.outbound);
    this.outbound = [];
    for (const frame of frames) {
      if (this.closed || this.socket.readyState !== this.socket.OPEN) return;
      try {
        this.socket.send(JSON.stringify(frame));
      } catch {}
    }
  }

  private deferForBackpressure(): void {
    const now = Date.now();
    if (this.backpressureSince === undefined) this.backpressureSince = now;
    if (now - this.backpressureSince >= DEFAULT_BACKPRESSURE_MAX_DELAY_MS) {
      this.flush(true);
      return;
    }
    if (this.backpressureRetryTimer !== undefined) return;
    this.backpressureRetryTimer = setTimeout(() => {
      this.backpressureRetryTimer = undefined;
      this.flush();
    }, DEFAULT_BACKPRESSURE_RETRY_MS);
    this.backpressureRetryTimer.unref?.();
  }

  close(code = 1000, reason?: string): void {
    if (this.closed) return;
    this.flush(true);
    try {
      this.socket.close(code, reason);
    } catch {}
  }

  private onClose(): void {
    if (this.closed) return;
    this.closed = true;
    if (this.flushTimer !== undefined) clearTimeout(this.flushTimer);
    if (this.backpressureRetryTimer !== undefined) clearTimeout(this.backpressureRetryTimer);
    if (this.heartbeatTimer !== undefined) clearInterval(this.heartbeatTimer);
    this.outbound = [];
    this.broadcaster.removeGlobalTarget(this);
    for (const sid of this.subscriptions.keys()) this.broadcaster.unsubscribe(sid, this);
    void this.controlQueue
      .then(() => this.detachAllTerminals())
      .catch(() => {})
      .finally(() => {
        this.terminalServices.clear();
      });
  }

  private async detachAllTerminals(): Promise<void> {
    for (const sid of this.attachedTerminals.keys()) {
      try {
        const service = await this.resolveTerminalService(sid);
        service.detachAllForSink(this.id);
      } catch {}
    }
    this.attachedTerminals.clear();
  }
}

function isLoopbackAddress(address: string | null): boolean {
  if (address === null) return false;
  const value = address.trim().toLowerCase();
  if (value === 'localhost' || value === '::1') return true;
  if (value.startsWith('127.')) return true;
  return value.startsWith('::ffff:127.');
}

function asStringArray(value: unknown): string[] {
  if (!Array.isArray(value)) return [];
  return value.filter((v): v is string => typeof v === 'string');
}

function parseAgentFilter(value: unknown): Record<string, AgentFilter> | undefined {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) return undefined;
  const out: Record<string, AgentFilter> = {};
  for (const [sid, ids] of Object.entries(value)) {
    if (!Array.isArray(ids)) continue;
    const set = new Set(ids.filter((v): v is string => typeof v === 'string'));
    if (set.size === 0) continue;
    out[sid] = set;
  }
  return out;
}

function rawDataToString(data: RawData): string {
  if (typeof data === 'string') return data;
  if (Buffer.isBuffer(data)) return data.toString('utf8');
  if (Array.isArray(data)) return Buffer.concat(data).toString('utf8');
  return Buffer.from(data as ArrayBuffer).toString('utf8');
}

interface CoalescableDelta {
  type: 'assistant.delta' | 'thinking.delta';
  seq: number;
  volatile: true;
  offset?: number;
  session_id?: string;
  timestamp: string;
  payload: {
    agentId?: string;
    turnId?: number;
    delta: string;
    [key: string]: unknown;
  };
}

function isCoalescableDelta(frame: unknown): frame is CoalescableDelta {
  if (typeof frame !== 'object' || frame === null) return false;
  const f = frame as Record<string, unknown>;
  if (f['volatile'] !== true) return false;
  const type = f['type'];
  if (type !== 'assistant.delta' && type !== 'thinking.delta') return false;
  const payload = f['payload'];
  if (typeof payload !== 'object' || payload === null) return false;
  return typeof (payload as Record<string, unknown>)['delta'] === 'string';
}

export function coalesceFrames(frames: readonly unknown[]): unknown[] {
  const out: unknown[] = [];
  for (const frame of frames) {
    const last = out.at(-1);
    if (
      last !== undefined &&
      isCoalescableDelta(last) &&
      isCoalescableDelta(frame) &&
      last.type === frame.type &&
      last.session_id === frame.session_id &&
      last.payload.agentId === frame.payload.agentId &&
      last.payload.turnId === frame.payload.turnId
    ) {
      out[out.length - 1] = {
        ...last,
        payload: { ...last.payload, delta: last.payload.delta + frame.payload.delta },
      };
    } else {
      out.push(frame);
    }
  }
  return out;
}
