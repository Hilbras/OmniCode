// Store tests: session filtering, chat reducer wiring and config getters.

import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it } from 'vitest';
import type { models } from '../src/api/generated';
import { useChatStore } from '../src/stores/chat';
import { useConfigStore } from '../src/stores/config';
import { useSessionsStore } from '../src/stores/sessions';

type SessionView = models.SessionView;

const session = (id: string, title: string): SessionView =>
  ({
    id,
    title,
    archived: false,
    last_seq: 1,
    created_at: '2026-01-01T00:00:00Z',
    updated_at: '2026-01-01T00:00:00Z',
    main_agent: 'main',
    plan_mode: false,
    prompt_running: false,
  }) as SessionView;

describe('stores', () => {
  beforeEach(() => {
    setActivePinia(createPinia());
  });

  it('filters sessions by title without touching the list', () => {
    const sessions = useSessionsStore();
    sessions.sessions = [session('s-1', 'Build the web shell'), session('s-2', 'Fix PTY resize')];
    sessions.filter = 'pty';
    expect(sessions.visible.map((row) => row.id)).toEqual(['s-2']);
    sessions.filter = '  ';
    expect(sessions.visible).toHaveLength(2);
  });

  it('applies events through the chat store and tracks the seq cursor', () => {
    const chat = useChatStore();
    chat.push({ kind: 'prompt_submitted', seq: 1, payload: { text: 'hi' } });
    chat.push({ kind: 'assistant_delta', seq: 2, payload: { text: 'hello' } });
    expect(chat.chat.entries.map((entry) => entry.role)).toEqual(['user', 'assistant']);
    expect(chat.chat.lastSeq).toBe(2);
  });

  it('reports the configured providers and default model', () => {
    const config = useConfigStore();
    config.providers = [
      {
        id: 'acme',
        label: 'Acme',
        base_url: 'x',
        wire: 'openai-chat',
        auth: 'bearer',
        models: [],
        preset: false,
        configured: true,
        has_key: true,
        denied: false,
      },
    ];
    config.defaultModel = 'acme/a-1';
    expect(config.configuredCount).toBe(1);
    expect(config.defaultModel).toBe('acme/a-1');
  });
});
