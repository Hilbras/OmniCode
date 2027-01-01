// Shell smoke (spec 0026 R8 without a browser): mount the shell against a
// fake daemon client, open a session, send a prompt and watch the answer
// stream in through the reducer. The same flow a Playwright run would drive.

import { beforeEach, describe, expect, it, vi } from 'vitest';
import { flushPromises, mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import AppShell from '../src/features/shell/AppShell.vue';
import type { DaemonClient } from '../src/api/daemon';
import { useChatStore } from '../src/stores/chat';
import { useSessionsStore } from '../src/stores/sessions';
import { useUiStore } from '../src/stores/ui';

const session = {
  id: 's-1',
  title: 'Web shell smoke',
  archived: false,
  last_seq: 1,
  created_at: '2026-01-01T00:00:00Z',
  updated_at: '2026-01-01T00:00:00Z',
  main_agent: 'main',
  plan_mode: false,
  prompt_running: false,
};

function fakeClient() {
  const frames: ((frame: unknown) => void)[] = [];
  const client = {
    listSessions: vi.fn(async () => ({ sessions: [session] })),
    createSession: vi.fn(async () => ({ session })),
    prompt: vi.fn(async () => ({ accepted: true })),
    connect: vi.fn(async () => {}),
    onFrame: (listener: (frame: unknown) => void) => {
      frames.push(listener);
      return () => {};
    },
    request: vi.fn(async () => ({ providers: [], default: null })),
    close: vi.fn(),
  };
  /** Push an event frame as the socket would. */
  const emit = (kind: string, seq: number, payload: Record<string, unknown> = {}) => {
    for (const listener of frames) {
      listener({ type: 'event', session_id: 's-1', event: { kind, seq, payload, ts: 0 } });
    }
  };
  return { client, emit };
}

describe('shell smoke', () => {
  let pinia: ReturnType<typeof createPinia>;
  beforeEach(() => {
    pinia = createPinia();
    setActivePinia(pinia);
  });

  it('opens a session, sends a prompt and renders the streamed answer', async () => {
    const { client, emit } = fakeClient();
    const sessions = useSessionsStore();
    const ui = useUiStore();
    const chat = useChatStore();
    sessions.sessions = [session as never];

    const wrapper = mount(AppShell, {
      props: { client: client as unknown as DaemonClient, hasToken: true },
      global: { plugins: [pinia] },
    });
    await flushPromises();

    // The sidebar lists the session; opening it starts the chat stream.
    expect(wrapper.text()).toContain('Web shell smoke');
    ui.openSession('s-1');
    await chat.open(client as unknown as DaemonClient, 's-1');
    await flushPromises();

    // The composer sends a prompt through the client.
    const textarea = wrapper.find('textarea');
    await textarea.setValue('hello there');
    await wrapper.find('form').trigger('submit');
    await flushPromises();
    expect(client.prompt).toHaveBeenCalledWith('s-1', 'hello there');

    // Events arrive as the socket would deliver them: user turn, then a
    // streamed assistant answer, rendered as markdown.
    emit('prompt_submitted', 1, { text: 'hello there' });
    emit('assistant_delta', 2, { text: 'Hi **there**' });
    await flushPromises();
    const text = wrapper.text();
    expect(text).toContain('hello there');
    expect(wrapper.find('.card.assistant strong').text()).toBe('there');
    expect(wrapper.find('.card.assistant').text()).toContain('Hi');

    // Tool cards render with their status.
    emit('tool_call_started', 3, { tool_call_id: 'c1', tool_name: 'Bash' });
    emit('tool_call_finished', 4, { tool_call_id: 'c1', output: 'ok' });
    await flushPromises();
    expect(wrapper.find('.card.tool').text()).toContain('Bash');
    expect(wrapper.find('.card.tool').attributes('data-status')).toBe('ok');
    wrapper.unmount();
  });

  it('shows the bootstrap banner without a token', async () => {
    const { client } = fakeClient();
    const wrapper = mount(AppShell, {
      props: { client: client as unknown as DaemonClient, hasToken: false },
      global: { plugins: [pinia] },
    });
    await flushPromises();
    expect(wrapper.text()).toContain('bootstrap URL');
    wrapper.unmount();
  });
});
