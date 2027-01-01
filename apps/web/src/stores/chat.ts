// Chat state of one session: replay + live events go through the same
// reducer, so reconnects are idempotent up to the `seq` cursor (spec 0026 R1/R2).

import { defineStore } from 'pinia';
import type { DaemonClient } from '../api/daemon';
import { isEventFrame } from '../api/daemon';
import { applyEvent, type ChatState, emptyChat } from '../lib/events';

interface ChatStoreState {
  sessionId?: string;
  chat: ChatState;
  connected: boolean;
  error?: string;
}

export const useChatStore = defineStore('chat', {
  state: (): ChatStoreState => ({ chat: emptyChat(), connected: false }),
  actions: {
    /** Open a session: replay history, then follow live events. */
    async open(client: DaemonClient, sessionId: string) {
      this.sessionId = sessionId;
      this.chat = emptyChat();
      client.onFrame((frame) => {
        if (isEventFrame(frame) && frame.session_id === sessionId) {
          this.chat = applyEvent(this.chat, frame.event);
        }
      });
      await client.connect(sessionId, 0);
      this.connected = true;
    },
    /** Apply a locally known event (e.g. optimistic user prompt). */
    push(event: { kind: string; seq: number; payload?: unknown }) {
      this.chat = applyEvent(this.chat, event);
    },
    markDisconnected() {
      this.connected = false;
    },
    fail(message: string) {
      this.error = message;
    },
  },
});
