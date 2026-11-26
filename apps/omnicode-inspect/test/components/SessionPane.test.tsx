// @vitest-environment jsdom
//
// Session-scoped pane: switching sessions must not keep the previous
// session's pending interactions on screen.

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';

import { createInspectClient } from '../../src/channel/client';
import { SessionPane } from '../../src/components/SessionPane';
import { ConnectionContext, type ConnectionValue } from '../../src/connection';

function envelope(data: unknown): Response {
  return new Response(JSON.stringify({ code: 0, msg: '', data }), {
    status: 200,
    headers: { 'content-type': 'application/json' },
  });
}

function questionWire(sessionId: string, text: string): Record<string, unknown> {
  return {
    question_id: `q-${sessionId}`,
    session_id: sessionId,
    questions: [
      {
        id: `pick-${sessionId}`,
        question: text,
        options: [
          { id: 'one', label: 'One' },
          { id: 'two', label: 'Two' },
        ],
      },
    ],
    created_at: '2026-11-25T00:00:00.000Z',
  };
}

function connectionValue(): ConnectionValue {
  return {
    config: { url: 'http://daemon.test', token: '' },
    baseUrl: 'http://daemon.test',
    klient: createInspectClient({ url: 'http://daemon.test' }),
    connect: () => {},
    disconnect: () => {},
  };
}

function pathOf(input: string | URL | Request): string {
  const url = input instanceof Request ? input.url : String(input);
  return new URL(url).pathname;
}

const QUESTIONS_BY_SESSION: Readonly<Record<string, readonly Record<string, unknown>[]>> = {
  'sess-a': [questionWire('sess-a', 'SESSION_A_PENDING_QUESTION')],
  'sess-b': [],
};

describe('SessionPane', () => {
  let container: HTMLDivElement;
  let root: Root;
  let queryClient: QueryClient;

  function render(sessionId: string): void {
    act(() => {
      root.render(
        <QueryClientProvider client={queryClient}>
          <ConnectionContext.Provider value={connectionValue()}>
            <SessionPane sessionId={sessionId} ready />
          </ConnectionContext.Provider>
        </QueryClientProvider>,
      );
    });
  }

  function button(label: string): HTMLButtonElement {
    const found = [...container.querySelectorAll('button')].find(
      (item) => item.textContent === label,
    );
    if (found === undefined) throw new Error(`no button labelled ${label}`);
    return found;
  }

  beforeEach(() => {
    queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: string | URL | Request) => {
        const path = pathOf(input);
        if (path.endsWith('/channels')) return envelope([]);
        const questionMatch = /\/sessions\/([^/]+)\/questions$/.exec(path);
        if (questionMatch !== null) {
          const sessionId = decodeURIComponent(questionMatch[1] ?? '');
          return envelope({ items: QUESTIONS_BY_SESSION[sessionId] ?? [] });
        }
        if (path.includes('/association')) {
          return envelope({ sessionId: 'sess-a', workspaceId: 'workspace', cwd: '/workspace' });
        }
        return envelope({ items: [] });
      }),
    );
    container = document.createElement('div');
    document.body.append(container);
    root = createRoot(container);
  });

  afterEach(() => {
    act(() => root.unmount());
    container.remove();
    queryClient.clear();
    vi.unstubAllGlobals();
  });

  it('drops the previous session pending interactions when the session changes', async () => {
    render('sess-a');
    await act(async () => {
      button('Load').click();
    });
    expect(container.textContent).toContain('SESSION_A_PENDING_QUESTION');

    render('sess-b');

    expect(container.textContent).not.toContain('SESSION_A_PENDING_QUESTION');
    expect(container.textContent).toContain('nothing pending');
  });
});