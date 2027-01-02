// One WebSocket per client with multi-session subscriptions, per-session
// cursors, ticket handshake, heartbeat, jittered reconnect and overflow resync.

import type { ClientFrame, EventFrame, ServerFrame } from './generated';

export interface TransportOptions {
  baseUrl: string;
  ticket: () => Promise<string>;
  onFrame: (frame: ServerFrame) => void;
  onStatus: (connected: boolean) => void;
}

const MAX_BACKOFF_MS = 15_000;
const HEARTBEAT_MS = 20_000;

export class EventTransport {
  private socket?: WebSocket;
  private closed = true;
  private retry = 0;
  private timer?: ReturnType<typeof setTimeout>;
  private heartbeat?: ReturnType<typeof setInterval>;
  private readonly cursors = new Map<string, number>();
  private primary?: string;
  private pingSeq = 0;

  constructor(private readonly options: TransportOptions) {}

  /** Subscribe a session from `after` (replays older events when needed). */
  subscribe(sessionId: string, after = 0): void {
    const current = this.cursors.get(sessionId);
    if (current === undefined || after > current) this.cursors.set(sessionId, after);
    this.closed = false;
    this.clearRetry();
    void this.ensureSocket();
  }

  /** Legacy single-session connect: replaces the primary subscription. */
  connect(sessionId: string, after = 0): void {
    if (this.primary && this.primary !== sessionId) this.cursors.delete(this.primary);
    this.primary = sessionId;
    this.subscribe(sessionId, after);
  }

  unsubscribe(sessionId: string): void {
    this.cursors.delete(sessionId);
    if (this.socket?.readyState === WebSocket.OPEN)
      this.send({ type: 'unsubscribe', session_id: sessionId });
    if (this.primary === sessionId) this.primary = undefined;
  }

  /** Force a reconnect (used after `subscriber_overflow`). */
  resync(): void {
    this.dropSocket();
    if (!this.closed) this.schedule();
  }

  close(): void {
    this.closed = true;
    this.clearRetry();
    this.clearHeartbeat();
    this.dropSocket();
  }

  private send(frame: ClientFrame): void {
    try {
      this.socket?.send(JSON.stringify(frame));
    } catch {
      /* the close handler reconnects */
    }
  }

  private clearRetry(): void {
    if (this.timer) {
      clearTimeout(this.timer);
      this.timer = undefined;
    }
  }

  private clearHeartbeat(): void {
    if (this.heartbeat) {
      clearInterval(this.heartbeat);
      this.heartbeat = undefined;
    }
  }

  private dropSocket(): void {
    const prior = this.socket;
    this.socket = undefined;
    this.clearHeartbeat();
    if (prior) {
      prior.onopen = null;
      prior.onmessage = null;
      prior.onclose = null;
      prior.onerror = null;
      prior.close();
    }
    this.options.onStatus(false);
  }

  private schedule(): void {
    if (this.closed || this.timer) return;
    const base = Math.min(1000 * 2 ** this.retry, MAX_BACKOFF_MS);
    const jitter = Math.floor(base * 0.15 * Math.random());
    this.retry += 1;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      if (!this.closed) void this.ensureSocket();
    }, base + jitter);
  }

  private async ensureSocket(): Promise<void> {
    if (this.closed || this.socket) return;
    let ticket: string;
    try {
      ticket = await this.options.ticket();
    } catch {
      this.schedule();
      return;
    }
    if (this.closed || this.socket) return;
    const url = `${this.options.baseUrl.replace(/^http/, 'ws')}/ws?ticket=${encodeURIComponent(ticket)}`;
    const socket = new WebSocket(url);
    this.socket = socket;
    socket.onopen = () => {
      if (this.socket !== socket) return;
      this.retry = 0;
      this.options.onStatus(true);
      for (const [sessionId, after] of this.cursors) {
        this.send({ type: 'subscribe', session_id: sessionId, after });
      }
      this.heartbeat = setInterval(() => {
        this.pingSeq += 1;
        this.send({ type: 'ping', id: `web-${this.pingSeq}` });
      }, HEARTBEAT_MS);
    };
    socket.onmessage = (message) => {
      if (this.socket !== socket) return;
      if (typeof message.data !== 'string') return;
      let frame: ServerFrame;
      try {
        frame = JSON.parse(message.data) as ServerFrame;
      } catch {
        return;
      }
      if (frame.type === 'event' && typeof frame.event.seq === 'number') {
        const current = this.cursors.get(frame.session_id) ?? 0;
        if (frame.event.seq > current) this.cursors.set(frame.session_id, frame.event.seq);
      }
      this.options.onFrame(frame);
      if (frame.type === 'error' && frame.code === 'subscriber_overflow') this.resync();
    };
    socket.onclose = () => {
      if (this.socket !== socket) return;
      this.socket = undefined;
      this.options.onStatus(false);
      this.clearHeartbeat();
      this.schedule();
    };
    socket.onerror = () => {
      /* onclose follows */
    };
  }
}

export function isEventFrame(frame: ServerFrame): frame is EventFrame {
  return frame.type === 'event';
}
