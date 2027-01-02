// Chat state of one session (WEB-09/10): history replay + live events share
// the same pure projector; reconnects resume from the last applied `seq`.

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import { isEventFrame } from '../api/daemon';
import {
  applyEvent,
  applyEvents,
  type ChatState,
  emptyChat,
  type SdkEventLike,
} from '../lib/events';

interface ChatStoreState {
  sessionId?: string;
  chat: ChatState;
  connected: boolean;
  loading: boolean;
  error?: string;
  historyExhausted: boolean;
}

let unsubscribe: (() => void) | undefined;
let openGeneration = 0;

export const useChatStore = defineStore('chat', {
  state: (): ChatStoreState => ({
    chat: emptyChat(),
    connected: false,
    loading: false,
    historyExhausted: false,
  }),
  actions: {
    /** Open a session: load history through the event cursor, then follow live. */
    async open(client: DaemonClient, sessionId: string) {
      const generation = ++openGeneration;
      this.sessionId = sessionId;
      this.chat = emptyChat();
      this.connected = false;
      this.loading = true;
      this.error = undefined;
      this.historyExhausted = false;
      unsubscribe?.();
      unsubscribe = client.onFrame((frame) => {
        if (this.sessionId !== sessionId) return;
        if (isEventFrame(frame) && frame.session_id === sessionId) {
          this.chat = applyEvent(this.chat, frame.event);
        }
      });
      await this.loadHistory(client, sessionId, generation);
      if (generation !== openGeneration) return;
      this.loading = false;
      await client.connect(sessionId, this.chat.lastSeq);
    },
    async loadHistory(client: DaemonClient, sessionId: string, generation: number) {
      let after = 0;
      let pages = 0;
      const maxEvents = 5000;
      try {
        while (after < maxEvents && pages < 10) {
          const query = new URLSearchParams({ after: String(after), limit: '1000' });
          const data = await client.request<{
            events?: SdkEventLike[];
            next_after?: number;
            has_more?: boolean;
          }>('GET', `/api/v1/sessions/${encodeURIComponent(sessionId)}/events?${query.toString()}`);
          if (generation !== openGeneration) return;
          if (!Array.isArray(data?.events)) break;
          this.chat = applyEvents(this.chat, data.events);
          pages += 1;
          const next = typeof data.next_after === 'number' ? data.next_after : after;
          if (!data.has_more || next <= after) {
            this.historyExhausted = true;
            break;
          }
          after = next;
        }
      } catch {
        /* older daemons or scripted mocks may not expose /events; live still works */
        this.historyExhausted = true;
      }
    },
    /** Apply a locally known event (e.g. optimistic user prompt). */
    push(event: { kind: string; seq: number; payload?: unknown }) {
      this.chat = applyEvent(this.chat, event);
    },
    setConnected(connected: boolean) {
      this.connected = connected;
    },
    markDisconnected() {
      this.connected = false;
    },
    fail(message: string) {
      this.error = message;
    },
  },
});
